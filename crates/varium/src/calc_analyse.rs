//! Classeur : Valeur cible, Solveur, Feuille de prévision, Anomalies et doublons
//! (menu Données). Les calculs viennent du moteur `varium-calc` ; ici, les
//! boîtes de dialogue, l'annulation et l'aperçu.
//!
//! Sous-module de `calc_ui` : il prolonge `CalcApp`.

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use varium_calc::{
    Anomaly, CellRef, ConstraintKind, ConstraintRhs, DuplicateGroup, ForecastOptions,
    ForecastReport, Range, SolverGoal, SolverMethod, SolverModel, SolverResult,
};

use super::{CalcApp, number_text};
use crate::tr::tr;

/// Rouge des messages d'erreur.
const ROUGE: Color32 = Color32::from_rgb(0xD0, 0x30, 0x2A);
/// Vert des réussites.
const VERT: Color32 = Color32::from_rgb(40, 150, 70);

/// Un nombre lisible, « ∞ » pour les bornes infinies du rapport de sensibilité.
fn nombre(x: f64) -> String {
    if x.is_infinite() || x.abs() >= 1e29 {
        if x < 0.0 {
            "−∞".into()
        } else {
            "∞".into()
        }
    } else {
        number_text(x)
    }
}

/// Plages séparées par « ; » ou « , » (`B2:B5; D2`).
fn plages(s: &str) -> Option<Vec<Range>> {
    let v: Vec<Range> = s
        .split([';', ','])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(Range::parse)
        .collect::<Option<_>>()?;
    (!v.is_empty()).then_some(v)
}

/// Un champ de référence (cellule ou plage), avec un bouton qui y met la
/// sélection de la grille (pratique au doigt).
fn champ_ref(ui: &mut egui::Ui, valeur: &mut String, selection: &str, largeur: f32) {
    ui.add(
        egui::TextEdit::singleline(valeur)
            .desired_width(largeur)
            .font(egui::TextStyle::Monospace),
    );
    if ui
        .button("⬚")
        .on_hover_text(tr("Prendre la sélection de la feuille"))
        .clicked()
    {
        *valeur = selection.to_string();
    }
}

// ---------------------------------------------------------------- Valeur cible

/// Boîte « Valeur cible ».
pub(super) struct ValeurCible {
    definir: String,
    cible: String,
    modifier: String,
    /// Message de l'issue : (texte, réussite).
    issue: Option<(String, bool)>,
    /// La valeur trouvée est écrite : « Garder » ou « Restaurer ».
    trouvee: bool,
}

// ---------------------------------------------------------------- Solveur

/// Une contrainte en cours de saisie.
#[derive(Clone)]
struct Contrainte {
    cellules: String,
    genre: ConstraintKind,
    second: String,
}

const GENRES: [ConstraintKind; 5] = [
    ConstraintKind::LessEq,
    ConstraintKind::GreaterEq,
    ConstraintKind::Equal,
    ConstraintKind::Integer,
    ConstraintKind::Binary,
];

fn genre_libelle(g: ConstraintKind) -> &'static str {
    match g {
        ConstraintKind::LessEq => "≤",
        ConstraintKind::GreaterEq => "≥",
        ConstraintKind::Equal => "=",
        ConstraintKind::Integer => tr("entier"),
        ConstraintKind::Binary => tr("binaire"),
    }
}

/// Boîte « Solveur ».
pub(super) struct Solveur {
    objectif: String,
    /// 0 : maximiser, 1 : minimiser, 2 : valeur.
    but: usize,
    valeur: String,
    variables: String,
    contraintes: Vec<Contrainte>,
    non_negatif: bool,
    methode: SolverMethod,
    erreur: Option<String>,
    resultat: Option<SolverResult>,
    /// Feuille du modèle résolu.
    feuille: usize,
    /// Hauteur de la pile d'annulation juste après la résolution.
    pile: usize,
}

// ---------------------------------------------------------------- Prévision

/// Boîte « Feuille de prévision ».
pub(super) struct Prevision {
    plage: String,
    horizon: usize,
    /// Niveau de confiance en pour cent.
    confiance: f64,
    /// 0 : automatique, 1 : aucune, m : imposée.
    saison: usize,
    /// Aperçu calculé et les réglages qui l'ont donné.
    apercu: Option<Apercu>,
}

/// L'aperçu d'une prévision : (plage, horizon, confiance, saison) et son résultat.
type Apercu = (String, usize, f64, usize, Result<ForecastReport, String>);

// ---------------------------------------------------------------- Anomalies

/// Fenêtre « Anomalies et doublons ».
pub(super) struct Anomalies {
    feuille: usize,
    plage: Range,
    anomalies: Vec<Anomaly>,
    doublons: Vec<DuplicateGroup>,
    approchants: bool,
}

impl CalcApp {
    /// La sélection, ou la zone de données autour de la cellule active.
    fn zone_active(&self) -> Range {
        let sel = self.selection();
        if sel.start == sel.end {
            self.wb.current_region(self.sheet, self.cur)
        } else {
            sel
        }
    }

    pub(super) fn ouvrir_valeur_cible(&mut self) {
        self.commit();
        self.valeur_cible = Some(ValeurCible {
            definir: self.cur.name(),
            cible: String::new(),
            modifier: String::new(),
            issue: None,
            trouvee: false,
        });
    }

    pub(super) fn ouvrir_solveur(&mut self) {
        self.commit();
        let sel = self.selection();
        self.solveur = Some(Solveur {
            objectif: self.cur.name(),
            but: 0,
            valeur: "0".into(),
            variables: if sel.start == sel.end {
                String::new()
            } else {
                sel.name()
            },
            contraintes: Vec::new(),
            non_negatif: true,
            methode: SolverMethod::Auto,
            erreur: None,
            resultat: None,
            feuille: self.sheet,
            pile: 0,
        });
    }

    pub(super) fn ouvrir_prevision(&mut self) {
        self.commit();
        self.prevision = Some(Prevision {
            plage: self.zone_active().name(),
            horizon: 12,
            confiance: 95.0,
            saison: 0,
            apercu: None,
        });
    }

    pub(super) fn ouvrir_anomalies(&mut self) {
        self.commit();
        let plage = self.zone_active();
        self.anomalies = Some(Anomalies {
            feuille: self.sheet,
            plage,
            anomalies: self.wb.detect_anomalies(self.sheet, plage),
            doublons: self.wb.find_duplicates(self.sheet, plage, &[], false),
            approchants: false,
        });
    }

    /// Une boîte de l'analyse est-elle ouverte (le clavier de la grille se tait) ?
    pub(super) fn analyse_ouverte(&self) -> bool {
        self.valeur_cible.is_some() || self.solveur.is_some() || self.prevision.is_some()
    }

    /// Les boîtes de l'analyse, à chaque image.
    pub(super) fn analyse_ui(&mut self, ctx: &egui::Context) {
        self.valeur_cible_ui(ctx);
        self.solveur_ui(ctx);
        self.prevision_ui(ctx);
        self.anomalies_ui(ctx);
    }

    // ------------------------------------------------------------ Valeur cible

    fn valeur_cible_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.valeur_cible.take() else {
            return;
        };
        let lang = crate::tr::lang();
        let sel = self.selection().name();
        let mut open = true;
        let mut lancer = false;
        let mut garder = false;
        let mut restaurer = false;
        crate::tactile::fenetre_haute(egui::Window::new(tr("Valeur cible")), ctx, 330.0)
            .id(egui::Id::unique("calc-valeur-cible"))
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Changer une cellule pour qu'une formule donne le résultat voulu.",
                ));
                ui.add_space(4.0);
                ui.add_enabled_ui(!d.trouvee, |ui| {
                    egui::Grid::new("calc-vc-grille")
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(tr("Cellule à définir"));
                            ui.horizontal(|ui| champ_ref(ui, &mut d.definir, &sel, 90.0));
                            ui.end_row();
                            ui.label(tr("Valeur à atteindre"));
                            ui.add(egui::TextEdit::singleline(&mut d.cible).desired_width(120.0));
                            ui.end_row();
                            ui.label(tr("Cellule à modifier"));
                            ui.horizontal(|ui| champ_ref(ui, &mut d.modifier, &sel, 90.0));
                            ui.end_row();
                        });
                });
                if let Some((m, ok)) = &d.issue {
                    ui.add_space(4.0);
                    ui.colored_label(if *ok { VERT } else { ROUGE }, m);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if d.trouvee {
                        garder = ui.button(tr("Garder la solution")).clicked();
                        restaurer = ui.button(tr("Restaurer")).clicked();
                    } else {
                        lancer = ui.button("OK").clicked();
                    }
                });
            });
        if lancer {
            let definir = CellRef::parse(&d.definir);
            let modifier = CellRef::parse(&d.modifier);
            let cible = varium_calc::parse_number(&d.cible);
            d.issue = Some(match (definir, cible, modifier) {
                (None, _, _) => (
                    trf!("Référence de cellule incorrecte : {r}", r = d.definir),
                    false,
                ),
                (_, _, None) => (
                    trf!("Référence de cellule incorrecte : {r}", r = d.modifier),
                    false,
                ),
                (_, None, _) => (
                    tr("La valeur à atteindre doit être un nombre").into(),
                    false,
                ),
                (Some(f), Some(t), Some(c)) => {
                    self.snapshot();
                    match self.wb.goal_seek(self.sheet, f, t, c) {
                        Ok(g) => {
                            d.trouvee = true;
                            self.cur = c;
                            self.anchor = c;
                            (
                                trf!(
                                    "Solution trouvée : {c} = {v} ({f} vaut {r})",
                                    c = c.name(),
                                    v = number_text(g.value),
                                    f = f.name(),
                                    r = number_text(g.result)
                                ),
                                true,
                            )
                        }
                        Err(e) => {
                            // La cellule a retrouvé sa saisie : rien à annuler.
                            self.undo.pop();
                            (e.message_in(lang), false)
                        }
                    }
                }
            });
        }
        if restaurer {
            self.undo_once();
            self.redo.clear();
            return;
        }
        if open && !garder {
            self.valeur_cible = Some(d);
        }
    }

    // ------------------------------------------------------------ Solveur

    /// Le modèle décrit par la boîte, ou ce qui ne va pas.
    fn modele_solveur(&self, d: &Solveur) -> Result<SolverModel, String> {
        let objectif = CellRef::parse(&d.objectif)
            .ok_or_else(|| trf!("Référence de cellule incorrecte : {r}", r = d.objectif))?;
        let vars = plages(&d.variables)
            .ok_or_else(|| tr("Indiquez les cellules variables (ex. B2:B5)").to_string())?;
        let but = match d.but {
            0 => SolverGoal::Maximize,
            1 => SolverGoal::Minimize,
            _ => SolverGoal::Value(
                varium_calc::parse_number(&d.valeur)
                    .ok_or_else(|| tr("La valeur à atteindre doit être un nombre").to_string())?,
            ),
        };
        let mut m = SolverModel::new(self.sheet, objectif, but, vars[0]);
        m.variables = vars;
        m.non_negative = d.non_negatif;
        m.method = d.methode;
        for c in &d.contraintes {
            let cellules = Range::parse(&c.cellules)
                .ok_or_else(|| trf!("Référence de cellule incorrecte : {r}", r = c.cellules))?;
            let second = if matches!(c.genre, ConstraintKind::Integer | ConstraintKind::Binary) {
                ConstraintRhs::Number(0.0)
            } else if let Some(x) = varium_calc::parse_number(&c.second) {
                ConstraintRhs::Number(x)
            } else if let Some(r) = Range::parse(&c.second) {
                ConstraintRhs::Cells(r)
            } else {
                return Err(trf!(
                    "Contrainte sur {c} : indiquez un nombre ou des cellules",
                    c = c.cellules
                ));
            };
            m = m.with(cellules, c.genre, second);
        }
        Ok(m)
    }

    fn solveur_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.solveur.take() else {
            return;
        };
        let lang = crate::tr::lang();
        let sel = self.selection().name();
        let mut open = true;
        let mut resoudre = false;
        let mut garder = false;
        let mut restaurer = false;
        crate::tactile::fenetre_haute(egui::Window::new(tr("Solveur")), ctx, 640.0)
            .id(egui::Id::unique("calc-solveur"))
            .open(&mut open)
            .default_width(480.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.add_enabled_ui(d.resultat.is_none(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Objectif"));
                        champ_ref(ui, &mut d.objectif, &sel, 80.0);
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut d.but, 0, tr("Maximiser"));
                        ui.radio_value(&mut d.but, 1, tr("Minimiser"));
                        ui.radio_value(&mut d.but, 2, tr("Valeur :"));
                        ui.add_enabled(
                            d.but == 2,
                            egui::TextEdit::singleline(&mut d.valeur).desired_width(80.0),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Cellules variables"));
                        champ_ref(ui, &mut d.variables, &sel, 140.0);
                    });
                    ui.separator();
                    ui.label(RichText::new(tr("Contraintes")).strong());
                    let mut retirer = None;
                    for (i, c) in d.contraintes.iter_mut().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            champ_ref(ui, &mut c.cellules, &sel, 90.0);
                            egui::ComboBox::from_id_salt(("calc-solveur-genre", i))
                                .width(70.0)
                                .selected_text(genre_libelle(c.genre))
                                .show_ui(ui, |ui| {
                                    for g in GENRES {
                                        ui.selectable_value(&mut c.genre, g, genre_libelle(g));
                                    }
                                });
                            if !matches!(c.genre, ConstraintKind::Integer | ConstraintKind::Binary)
                            {
                                ui.add(
                                    egui::TextEdit::singleline(&mut c.second)
                                        .desired_width(80.0)
                                        .hint_text(tr("nombre ou cellule")),
                                );
                            }
                            if ui
                                .button("✕")
                                .on_hover_text(tr("Retirer la contrainte"))
                                .clicked()
                            {
                                retirer = Some(i);
                            }
                        });
                    }
                    if let Some(i) = retirer {
                        d.contraintes.remove(i);
                    }
                    if ui.button(tr("+ Ajouter une contrainte")).clicked() {
                        // Le plus souvent, une borne sur les cellules variables.
                        let cellules = if d.variables.trim().is_empty() {
                            sel.clone()
                        } else {
                            d.variables.clone()
                        };
                        d.contraintes.push(Contrainte {
                            cellules,
                            genre: ConstraintKind::LessEq,
                            second: String::new(),
                        });
                    }
                    ui.checkbox(
                        &mut d.non_negatif,
                        tr("Variables sans contrainte non négatives"),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Méthode"));
                        ui.selectable_value(&mut d.methode, SolverMethod::Auto, tr("Automatique"));
                        ui.selectable_value(&mut d.methode, SolverMethod::Linear, tr("Linéaire"));
                        ui.selectable_value(
                            &mut d.methode,
                            SolverMethod::NonLinear,
                            tr("Non linéaire"),
                        );
                    });
                });
                if let Some(e) = &d.erreur {
                    ui.colored_label(ROUGE, e);
                }
                if let Some(r) = &d.resultat {
                    ui.separator();
                    resultat_solveur(ui, r, lang);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| match &d.resultat {
                    Some(r) if r.is_success() => {
                        garder = ui.button(tr("Garder la solution")).clicked();
                        restaurer = ui
                            .button(tr("Restaurer"))
                            .on_hover_text(tr(
                                "Remettre les valeurs d'origine des cellules variables",
                            ))
                            .clicked();
                    }
                    Some(_) => {
                        if ui.button(tr("Modifier le modèle")).clicked() {
                            d.resultat = None;
                        }
                    }
                    None => resoudre = ui.button(tr("Résoudre")).clicked(),
                });
            });
        if resoudre {
            match self.modele_solveur(&d) {
                Ok(m) => {
                    self.snapshot();
                    let r = self.wb.solve(&m);
                    if !r.is_success() {
                        // Les saisies d'origine sont déjà remises.
                        self.undo.pop();
                    }
                    d.erreur = None;
                    d.feuille = m.sheet;
                    d.pile = self.undo.len();
                    d.resultat = Some(r);
                }
                Err(e) => d.erreur = Some(e),
            }
        }
        if restaurer && let Some(r) = &d.resultat {
            self.wb.restore_inputs(d.feuille, &r.original);
            if self.undo.len() == d.pile {
                self.undo.pop();
            }
            self.notify(ctx, tr("Valeurs d'origine restaurées"), false);
            return;
        }
        if open && !garder {
            self.solveur = Some(d);
        }
    }

    // ------------------------------------------------------------ Prévision

    fn prevision_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.prevision.take() else {
            return;
        };
        let lang = crate::tr::lang();
        let sel = self.selection().name();
        let options = |d: &Prevision| ForecastOptions {
            horizon: d.horizon,
            confidence: d.confiance / 100.0,
            seasonality: match d.saison {
                0 => None,
                m => Some(m),
            },
            lang,
        };
        // Aperçu recalculé quand un réglage change.
        let cle = (d.plage.clone(), d.horizon, d.confiance, d.saison);
        let a_jour = d
            .apercu
            .as_ref()
            .is_some_and(|(p, h, c, s, _)| (p.clone(), *h, *c, *s) == cle);
        if !a_jour {
            let res = match Range::parse(&d.plage) {
                Some(r) => self
                    .wb
                    .forecast_table(self.sheet, r, &options(&d))
                    .map_err(|e| e.message_in(lang)),
                None => Err(trf!("Référence de cellule incorrecte : {r}", r = d.plage)),
            };
            d.apercu = Some((cle.0, cle.1, cle.2, cle.3, res));
        }
        let mut open = true;
        let mut creer = false;
        crate::tactile::fenetre_haute(egui::Window::new(tr("Feuille de prévision")), ctx, 640.0)
            .id(egui::Id::unique("calc-prevision"))
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Une ou deux colonnes : les dates (facultatives) puis les valeurs. La prévision suit la tendance et la saison (lissage exponentiel, PREVISION.ETS).",
                ));
                egui::Grid::new("calc-prev-grille")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr("Données"));
                        ui.horizontal(|ui| champ_ref(ui, &mut d.plage, &sel, 120.0));
                        ui.end_row();
                        ui.label(tr("Prévoir"));
                        ui.add(
                            egui::DragValue::new(&mut d.horizon)
                                .range(1..=varium_calc::MAX_FORECAST_HORIZON)
                                .suffix(tr(" pas")),
                        );
                        ui.end_row();
                        ui.label(tr("Confiance"));
                        ui.add(
                            egui::DragValue::new(&mut d.confiance)
                                .range(50.0..=99.9)
                                .speed(0.5)
                                .custom_formatter(|v, _| number_text(v))
                                .custom_parser(varium_calc::parse_number)
                                .suffix(" %"),
                        );
                        ui.end_row();
                        ui.label(tr("Saisonnalité"));
                        ui.horizontal_wrapped(|ui| {
                            if ui.selectable_label(d.saison == 0, tr("Automatique")).clicked() {
                                d.saison = 0;
                            }
                            if ui.selectable_label(d.saison == 1, tr("Aucune")).clicked() {
                                d.saison = 1;
                            }
                            let mut m = if d.saison >= 2 { d.saison } else { 12 };
                            let imposee = d.saison >= 2;
                            if ui.selectable_label(imposee, tr("Imposée")).clicked() && !imposee {
                                d.saison = m;
                            }
                            if d.saison >= 2
                                && ui.add(egui::DragValue::new(&mut m).range(2..=366)).changed()
                            {
                                d.saison = m;
                            }
                        });
                        ui.end_row();
                    });
                ui.separator();
                match d.apercu.as_ref().map(|a| &a.4) {
                    Some(Ok(rep)) => {
                        let saison = if rep.season <= 1 {
                            tr("sans saison").to_string()
                        } else {
                            trf!("saison de {m} pas", m = rep.season)
                        };
                        ui.label(RichText::new(trf!("Aperçu ({saison})", saison)).strong());
                        let w = ui.available_width().min(520.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 150.0), Sense::hover());
                        dessiner_prevision(ui, r, rep);
                        ui.horizontal_wrapped(|ui| {
                            for (c, t) in [
                                (Color32::from_rgb(0x2F, 0x74, 0xD6), tr("Historique")),
                                (Color32::from_rgb(0xE0, 0x7A, 0x1F), tr("Prévision")),
                                (
                                    Color32::from_rgb(0xE0, 0x7A, 0x1F).gamma_multiply(0.35),
                                    tr("Intervalle de confiance"),
                                ),
                            ] {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::new(14.0, 8.0), Sense::hover());
                                ui.painter().rect_filled(r, 2.0, c);
                                ui.label(RichText::new(t).small());
                            }
                        });
                        if let Some(der) = rep.rows.iter().rev().find(|r| r.value.is_none())
                            && let (Some(p), Some(lo), Some(hi)) = (der.forecast, der.lower, der.upper)
                        {
                            ui.label(
                                RichText::new(trf!(
                                    "Dernière valeur prévue : {p} (de {lo} à {hi})",
                                    p = number_text(p),
                                    lo = number_text(lo),
                                    hi = number_text(hi)
                                ))
                                .small(),
                            );
                        }
                    }
                    Some(Err(e)) => {
                        ui.colored_label(ROUGE, e);
                    }
                    None => {}
                }
                ui.separator();
                let ok = matches!(d.apercu.as_ref().map(|a| &a.4), Some(Ok(_)));
                creer = ui
                    .add_enabled(ok, egui::Button::new(tr("Créer la feuille de prévision")))
                    .clicked();
            });
        if creer && let Some(r) = Range::parse(&d.plage) {
            self.snapshot();
            match self.wb.forecast_sheet(self.sheet, r, &options(&d)) {
                Ok(rep) => {
                    if let Some(s) = rep.sheet {
                        self.sheet = s;
                        self.cur = CellRef::new(0, 0);
                        self.anchor = self.cur;
                        self.show_sheet_chart();
                    }
                    self.notify(ctx, tr("Feuille de prévision créée"), false);
                    return;
                }
                Err(e) => {
                    self.undo.pop();
                    self.notify(ctx, e.message_in(lang), true);
                }
            }
        }
        if open {
            self.prevision = Some(d);
        }
    }

    // ------------------------------------------------------------ Anomalies

    fn anomalies_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.anomalies.take() else {
            return;
        };
        let lang = crate::tr::lang();
        let mut aller: Option<CellRef> = None;
        let mut supprimer = false;
        let mut relancer = false;
        let mut ouvert = true;
        let contenu = |ui: &mut egui::Ui,
                       d: &mut Anomalies,
                       aller: &mut Option<CellRef>,
                       supprimer: &mut bool,
                       relancer: &mut bool| {
            ui.label(
                RichText::new(trf!("Plage examinée : {r}", r = d.plage.name()))
                    .small()
                    .weak(),
            );
            ui.label(RichText::new(tr("Anomalies")).strong());
            if d.anomalies.is_empty() {
                ui.colored_label(VERT, tr("✔ Aucune anomalie repérée."));
            } else {
                ui.label(
                    RichText::new(tr("Touchez une remarque pour aller à la cellule.")).small(),
                );
            }
            egui::ScrollArea::vertical()
                .id_salt("calc-anomalies-liste")
                .max_height(260.0)
                .show(ui, |ui| {
                    for a in &d.anomalies {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(a.cell.name())
                                    .monospace()
                                    .color(Color32::from_rgb(200, 120, 20)),
                            );
                            if ui.link(a.explanation_in(lang)).clicked() {
                                *aller = Some(a.cell);
                            }
                        });
                    }
                });
            ui.separator();
            ui.label(RichText::new(tr("Doublons")).strong());
            if ui
                .checkbox(
                    &mut d.approchants,
                    tr("Lignes presque identiques aussi (casse, accents, petites fautes)"),
                )
                .changed()
            {
                *relancer = true;
            }
            if d.doublons.is_empty() {
                ui.colored_label(VERT, tr("✔ Aucune ligne en double."));
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("calc-doublons-liste")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for g in &d.doublons {
                            if ui.link(g.explanation_in(lang)).clicked()
                                && let Some(&r) = g.rows.get(1)
                            {
                                *aller = Some(CellRef::new(r, d.plage.start.col));
                            }
                        }
                    });
                let n: usize = d.doublons.iter().map(|g| g.rows.len() - 1).sum();
                *supprimer = ui
                    .button(trf!("Supprimer les doublons ({n} ligne(s))", n))
                    .on_hover_text(tr(
                        "Garde la première ligne de chaque groupe ; Annuler pour revenir en arrière",
                    ))
                    .clicked();
            }
            ui.add_space(4.0);
            if ui.button(tr("Examiner à nouveau")).clicked() {
                *relancer = true;
            }
        };
        if crate::tactile::tiroirs(ctx) {
            crate::tactile::tiroir(
                ctx,
                "calc-anomalies",
                tr("Anomalies et doublons"),
                &mut ouvert,
                true,
                |ui| contenu(ui, &mut d, &mut aller, &mut supprimer, &mut relancer),
            );
        } else {
            crate::tactile::fenetre_haute(
                egui::Window::new(tr("Anomalies et doublons")),
                ctx,
                600.0,
            )
            .id(egui::Id::unique("calc-anomalies"))
            .open(&mut ouvert)
            .default_width(500.0)
            .resizable(true)
            .show(ctx, |ui| {
                contenu(ui, &mut d, &mut aller, &mut supprimer, &mut relancer)
            });
        }
        if let Some(c) = aller
            && d.feuille < self.wb.sheets.len()
        {
            self.sheet = d.feuille;
            self.cur = c;
            self.anchor = c;
            self.voir_cellule = true;
        }
        if supprimer {
            let n = self.supprimer_doublons(d.feuille, d.plage, &d.doublons);
            self.notify(ctx, trf!("{n} ligne(s) en double supprimée(s)", n), false);
            relancer = true;
        }
        if relancer {
            self.commit();
            d.anomalies = self.wb.detect_anomalies(d.feuille, d.plage);
            d.doublons = self
                .wb
                .find_duplicates(d.feuille, d.plage, &[], d.approchants);
        }
        if ouvert {
            self.anomalies = Some(d);
        }
    }

    /// Retire de la plage les lignes en double (la première de chaque groupe est
    /// gardée) : les lignes suivantes remontent dans la plage, le reste de la
    /// feuille ne bouge pas. Annulable. Renvoie le nombre de lignes retirées.
    fn supprimer_doublons(
        &mut self,
        feuille: usize,
        plage: Range,
        groupes: &[DuplicateGroup],
    ) -> usize {
        let retirees: std::collections::BTreeSet<u32> = groupes
            .iter()
            .flat_map(|g| g.rows.iter().skip(1).copied())
            .collect();
        if retirees.is_empty() || feuille >= self.wb.sheets.len() {
            return 0;
        }
        self.snapshot();
        let (lignes, _) = self.wb.used_size(feuille);
        let fin = plage.end.row.min(lignes.saturating_sub(1));
        let (c0, c1) = (plage.start.col, plage.end.col);
        let mut cible = plage.start.row;
        for r in plage.start.row..=fin {
            if retirees.contains(&r) {
                continue;
            }
            if cible != r {
                let ligne = Range::new(CellRef::new(r, c0), CellRef::new(r, c1));
                let clip = self.wb.copy_range(feuille, ligne);
                self.wb.paste(feuille, CellRef::new(cible, c0), &clip);
            }
            cible += 1;
        }
        if cible <= fin {
            self.wb.clear_range(
                feuille,
                Range::new(CellRef::new(cible, c0), CellRef::new(fin, c1)),
            );
        }
        self.wb.invalidate();
        retirees.len()
    }
}

/// Le compte rendu du Solveur : message, objectif, valeurs, sensibilité.
fn resultat_solveur(ui: &mut egui::Ui, r: &SolverResult, lang: varium_core::Lang) {
    ui.colored_label(
        if r.is_success() { VERT } else { ROUGE },
        r.message_in(lang),
    );
    if !r.is_success() {
        return;
    }
    ui.label(trf!("Objectif : {v}", v = nombre(r.objective)));
    egui::ScrollArea::vertical()
        .id_salt("calc-solveur-res")
        .max_height(260.0)
        .show(ui, |ui| {
            egui::Grid::new("calc-solveur-valeurs")
                .striped(true)
                .num_columns(2)
                .show(ui, |ui| {
                    for (c, v) in &r.values {
                        ui.label(RichText::new(c.name()).monospace());
                        ui.label(nombre(*v));
                        ui.end_row();
                    }
                });
            let Some(s) = &r.sensitivity else {
                return;
            };
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Rapport de sensibilité")).strong());
            egui::ScrollArea::horizontal()
                .id_salt("calc-solveur-sens")
                .show(ui, |ui| {
                    egui::Grid::new("calc-solveur-sens-var")
                        .striped(true)
                        .show(ui, |ui| {
                            for t in [
                                tr("Cellule"),
                                tr("Valeur"),
                                tr("Coût réduit"),
                                tr("Coefficient"),
                                tr("Hausse permise"),
                                tr("Baisse permise"),
                            ] {
                                ui.label(RichText::new(t).small().strong());
                            }
                            ui.end_row();
                            for v in &s.variables {
                                ui.label(RichText::new(v.cell.name()).monospace());
                                for x in [
                                    v.value,
                                    v.reduced_cost,
                                    v.objective_coefficient,
                                    v.allowable_increase,
                                    v.allowable_decrease,
                                ] {
                                    ui.label(nombre(x));
                                }
                                ui.end_row();
                            }
                        });
                    if s.constraints.is_empty() {
                        return;
                    }
                    ui.add_space(4.0);
                    egui::Grid::new("calc-solveur-sens-con")
                        .striped(true)
                        .show(ui, |ui| {
                            for t in [
                                tr("Contrainte"),
                                tr("Valeur"),
                                tr("Prix fictif"),
                                tr("Second membre"),
                                tr("Hausse permise"),
                                tr("Baisse permise"),
                            ] {
                                ui.label(RichText::new(t).small().strong());
                            }
                            ui.end_row();
                            for c in &s.constraints {
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}",
                                        c.cell.name(),
                                        genre_libelle(c.kind)
                                    ))
                                    .monospace(),
                                );
                                for x in [
                                    c.value,
                                    c.shadow_price,
                                    c.rhs,
                                    c.allowable_increase,
                                    c.allowable_decrease,
                                ] {
                                    ui.label(nombre(x));
                                }
                                ui.end_row();
                            }
                        });
                });
        });
}

/// Petit graphique de l'aperçu : historique, prévision et bande de confiance.
fn dessiner_prevision(ui: &egui::Ui, r: Rect, rep: &ForecastReport) {
    let p = ui.painter_at(r);
    p.rect_filled(r, 4.0, ui.visuals().extreme_bg_color);
    let n = rep.rows.len();
    if n < 2 {
        return;
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for row in &rep.rows {
        for v in [row.value, row.forecast, row.lower, row.upper]
            .into_iter()
            .flatten()
        {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return;
    }
    if hi - lo < 1e-12 {
        hi += 1.0;
        lo -= 1.0;
    }
    let zone = r.shrink(8.0);
    let x = |i: usize| zone.left() + zone.width() * i as f32 / (n - 1) as f32;
    let y = |v: f64| zone.bottom() - zone.height() * ((v - lo) / (hi - lo)) as f32;
    let bleu = Color32::from_rgb(0x2F, 0x74, 0xD6);
    let orange = Color32::from_rgb(0xE0, 0x7A, 0x1F);
    // Bande de confiance : un trapèze par pas.
    for i in 1..n {
        let (a, b) = (&rep.rows[i - 1], &rep.rows[i]);
        if let (Some(la), Some(ua), Some(lb), Some(ub)) = (a.lower, a.upper, b.lower, b.upper) {
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(x(i - 1), y(ua)),
                    Pos2::new(x(i), y(ub)),
                    Pos2::new(x(i), y(lb)),
                    Pos2::new(x(i - 1), y(la)),
                ],
                orange.gamma_multiply(0.25),
                Stroke::NONE,
            ));
        }
    }
    let ligne = |f: &dyn Fn(&varium_calc::ForecastRow) -> Option<f64>, c: Color32| {
        let pts: Vec<Pos2> = rep
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| f(row).map(|v| Pos2::new(x(i), y(v))))
            .collect();
        if pts.len() >= 2 {
            p.add(egui::Shape::line(pts, Stroke::new(2.0, c)));
        }
    };
    ligne(&|row| row.value, bleu);
    ligne(&|row| row.forecast, orange);
}

// Les tests restent à la fin du fichier (clippy : items_after_test_module).
#[cfg(test)]
mod tests {
    use super::*;

    fn app(lignes: &[&[&str]]) -> CalcApp {
        let mut a = CalcApp::new(None);
        a.wb = varium_calc::Workbook::new();
        for (r, l) in lignes.iter().enumerate() {
            for (c, v) in l.iter().enumerate() {
                a.wb.set_input(0, CellRef::new(r as u32, c as u32), v);
            }
        }
        a
    }

    #[test]
    fn supprimer_les_doublons_dans_la_plage() {
        let mut a = app(&[
            &["Ville", "Pays", "", "garder"],
            &["Lyon", "France", "", "1"],
            &["Paris", "France", "", "2"],
            &["Lyon", "France", "", "3"],
            &["Nice", "France", "", "4"],
            &["Paris", "France", "", "5"],
        ]);
        let plage = Range::new(CellRef::new(0, 0), CellRef::new(5, 1));
        let g = a.wb.find_duplicates(0, plage, &[], false);
        assert_eq!(a.supprimer_doublons(0, plage, &g), 2);
        let col = |a: &CalcApp, c: u32| -> Vec<String> {
            (0..6)
                .map(|r| a.wb.display(0, CellRef::new(r, c)))
                .collect()
        };
        assert_eq!(col(&a, 0), ["Ville", "Lyon", "Paris", "Nice", "", ""]);
        // Hors de la plage, rien ne bouge.
        assert_eq!(col(&a, 3), ["garder", "1", "2", "3", "4", "5"]);
        // Annulable.
        a.undo_once();
        assert_eq!(
            col(&a, 0),
            ["Ville", "Lyon", "Paris", "Lyon", "Nice", "Paris"]
        );
    }

    #[test]
    fn modele_du_solveur() {
        let mut a = app(&[&["2", "3", "=A1+B1"]]);
        let mut d = Solveur {
            objectif: "C1".into(),
            but: 0,
            valeur: "0".into(),
            variables: "A1; B1".into(),
            contraintes: vec![
                Contrainte {
                    cellules: "A1:B1".into(),
                    genre: ConstraintKind::LessEq,
                    second: "4".into(),
                },
                Contrainte {
                    cellules: "A1".into(),
                    genre: ConstraintKind::Integer,
                    second: String::new(),
                },
            ],
            non_negatif: true,
            methode: SolverMethod::Auto,
            erreur: None,
            resultat: None,
            feuille: 0,
            pile: 0,
        };
        let m = a.modele_solveur(&d).unwrap();
        assert_eq!(m.variables.len(), 2);
        assert_eq!(m.constraints.len(), 2);
        assert_eq!(m.constraints[0].rhs, ConstraintRhs::Number(4.0));
        let r = a.wb.solve(&m);
        assert!(r.is_success(), "{}", r.message());
        assert!((r.objective - 8.0).abs() < 1e-6);
        d.variables = "B".into();
        assert!(a.modele_solveur(&d).is_err());
        d.variables = "A1:B1".into();
        d.contraintes[0].second = "x".into();
        assert!(a.modele_solveur(&d).is_err());
        assert_eq!(nombre(f64::INFINITY), "∞");
        assert_eq!(plages("A1:A3, C2").map(|v| v.len()), Some(2));
    }
}
