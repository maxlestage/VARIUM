//! Classeur : « Garde-fou des totaux » (Données → Garde-fou sur la cellule…).
//!
//! On épingle une règle sur une cellule (« ce solde ne doit jamais être négatif »,
//! « ce total doit rester égal à 100 % ») ; pendant la saisie d'une autre cellule,
//! la barre d'état prévient avant même de valider si la saisie franchirait le
//! garde-fou (simulation de « Qui dépend de moi ? »), la grille marque les cellules
//! gardées et une pastille rappelle les garde-fous franchis. Les règles viennent du
//! moteur `varium-calc` ([`varium_calc::GardeFou`]).
//!
//! Sous-module de `calc_ui` : il prolonge `CalcApp`.

use egui::{Align2, Color32, RichText, Vec2};
use varium_calc::{
    AlerteGarde, CellRef, GardeFou, GardeSuggere, Impact, RaisonGarde, RegleGarde, Value,
};

use super::{CalcApp, number_text};
use crate::tr::tr;

/// Rouge des garde-fous franchis.
pub(super) const ROUGE_GARDE: Color32 = Color32::from_rgb(0xD0, 0x30, 0x2A);
/// Bleu du repère d'une cellule gardée et respectée.
pub(super) const BLEU_GARDE: Color32 = Color32::from_rgb(0x2E, 0x7D, 0xC8);

/// Les règles proposées, dans l'ordre des boutons.
const CHOIX: [&str; 5] = [
    crate::tr::n_("Jamais négatif"),
    crate::tr::n_("Au moins…"),
    crate::tr::n_("Au plus…"),
    crate::tr::n_("Entre… et…"),
    crate::tr::n_("Toujours égal à…"),
];

/// État de la fenêtre « Garde-fou ».
pub(super) struct GardeDlg {
    feuille: usize,
    cellule: CellRef,
    /// Indice dans [`CHOIX`].
    choix: usize,
    a: String,
    b: String,
    note: String,
    erreur: Option<String>,
    /// La liste des garde-fous suggérés s'ouvre d'elle-même (« Garde-fous suggérés… »).
    devines_ouverts: bool,
}

/// Cache des garde-fous suggérés (« Garde-fou deviné »), refait quand le classeur
/// change, et le choix « Ne plus proposer » pour le classeur ouvert.
#[derive(Default)]
pub(super) struct GardesDevines {
    generation: Option<u64>,
    suggestions: Vec<GardeSuggere>,
    pub(super) masques: bool,
}

/// Cache des garde-fous franchis, refait quand le classeur change.
#[derive(Default)]
pub(super) struct GardesFranchis {
    generation: Option<u64>,
    pub(super) alertes: Vec<AlerteGarde>,
}

/// Lit une borne : « 1 500 », « 12,5 », « 100 % » (= 1), « -3 ».
fn lire_borne(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Some(p) = t.strip_suffix('%') {
        return varium_calc::parse_number(p.trim()).map(|x| x / 100.0);
    }
    varium_calc::parse_number(t)
}

impl CalcApp {
    /// Ouvre la fenêtre « Garde-fou » pour la cellule active.
    pub(super) fn ouvrir_garde(&mut self) {
        self.commit();
        let (feuille, cellule) = (self.sheet, self.cur);
        let fmt = |x: f64| self.texte_borne(feuille, cellule, x);
        let (choix, a, b, note) = match self.wb.garde(feuille, cellule) {
            Some(g) => {
                let (choix, a, b) = match g.regle {
                    RegleGarde::Positif => (0, String::new(), String::new()),
                    RegleGarde::Minimum { valeur } => (1, fmt(valeur), String::new()),
                    RegleGarde::Maximum { valeur } => (2, fmt(valeur), String::new()),
                    RegleGarde::Entre { min, max } => (3, fmt(min), fmt(max)),
                    RegleGarde::Egal { valeur } => (4, fmt(valeur), String::new()),
                };
                (choix, a, b, g.note.clone())
            }
            None => {
                // Par défaut : jamais négatif, et la valeur actuelle comme borne.
                let a = match self.wb.value(feuille, cellule) {
                    Value::Number(n) => fmt(n),
                    _ => String::new(),
                };
                (0, a.clone(), a, String::new())
            }
        };
        self.garde_dlg = Some(GardeDlg {
            feuille,
            cellule,
            choix,
            a,
            b,
            note,
            erreur: None,
            devines_ouverts: false,
        });
    }

    /// « Garde-fous suggérés… » : la fenêtre « Garde-fou », liste des suggestions
    /// ouverte, sur la première cellule suggérée (ou la cellule active).
    pub(super) fn ouvrir_devines(&mut self) {
        self.commit();
        self.devines.masques = false;
        if let Some(g) = self.gardes_devines().first() {
            let (s, c) = (g.feuille, g.garde.cellule);
            self.aller_a(s, c);
        }
        self.ouvrir_garde();
        if let Some(d) = &mut self.garde_dlg {
            d.devines_ouverts = true;
        }
        if self.gardes_devines().is_empty() {
            self.toast = Some((
                tr("Aucun garde-fou évident à proposer : pas de solde, de parts à 100 % ni de plafond reconnus.").into(),
                self.now,
                false,
            ));
        }
    }

    /// Les garde-fous que Varium devine (refaits quand le classeur change).
    pub(super) fn gardes_devines(&mut self) -> &[GardeSuggere] {
        let g = self.wb.generation();
        if self.devines.generation != Some(g) {
            self.devines.suggestions = self.wb.gardes_devines();
            self.devines.generation = Some(g);
        }
        &self.devines.suggestions
    }

    /// Pourquoi Varium propose ce garde-fou, en clair (aussi gardé comme note).
    fn raison_texte(&self, g: &GardeSuggere) -> String {
        match g.raison {
            RaisonGarde::Solde => tr("un solde ne devrait pas passer sous zéro").to_string(),
            RaisonGarde::Parts => tr("des parts doivent toujours faire 100 %").to_string(),
            RaisonGarde::Plafond { plafond } => {
                let lieu = self.lieu(g.feuille, plafond);
                trf!("plafond indiqué en {lieu}", lieu)
            }
        }
    }

    /// Épingle des garde-fous suggérés (une seule étape d'annulation) ; rend le
    /// nombre de garde-fous épinglés.
    fn epingler_devines(&mut self, choix: &[GardeSuggere]) -> usize {
        if choix.is_empty() {
            return 0;
        }
        self.snapshot();
        let mut n = 0;
        for g in choix {
            let mut garde = g.garde.clone();
            garde.note = self.raison_texte(g);
            if self.wb.poser_garde(g.feuille, garde) {
                n += 1;
            }
        }
        if n == 0 {
            self.undo.pop();
        }
        n
    }

    /// Pastille discrète de la barre d'état : « 💡 3 garde-fous suggérés », tant que
    /// le classeur n'a aucun garde-fou et qu'on ne l'a pas écartée.
    pub(super) fn pastille_devines(&mut self, ui: &mut egui::Ui) {
        if self.edit.is_some()
            || self.devines.masques
            || self.garde_dlg.is_some()
            || self.wb.gardes().next().is_some()
        {
            return;
        }
        let n = self.gardes_devines().len();
        if n == 0 {
            return;
        }
        let texte = if n == 1 {
            tr("1 garde-fou suggéré").to_string()
        } else {
            trf!("{n} garde-fous suggérés", n)
        };
        ui.separator();
        if ui
            .add(egui::Button::new(RichText::new(format!("💡 {texte}")).color(BLEU_GARDE)).small())
            .on_hover_text(tr(
                "Varium a repéré des soldes, des parts ou des plafonds à surveiller. Cliquez pour les voir et les épingler d'un clic.",
            ))
            .clicked()
        {
            self.ouvrir_devines();
        }
    }

    /// La liste des garde-fous suggérés, dans la fenêtre « Garde-fou ». Rend les
    /// suggestions choisies et l'éventuelle cellule où aller.
    fn liste_devines(
        &self,
        ui: &mut egui::Ui,
        devines: &[GardeSuggere],
        ouverte: bool,
        masquer: &mut bool,
    ) -> (Vec<GardeSuggere>, Option<(usize, CellRef)>) {
        let mut choix = Vec::new();
        let mut aller = None;
        egui::CollapsingHeader::new(trf!("💡 Garde-fous suggérés ({n})", n = devines.len()))
            .id_salt("calc-gardes-devines")
            .default_open(ouverte)
            .open(ouverte.then_some(true))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Varium a repéré ces cellules à surveiller. Chaque règle est respectée en ce moment.",
                    ))
                    .weak(),
                );
                egui::ScrollArea::vertical()
                    .id_salt("calc-gardes-devines-liste")
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for g in devines {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .small_button(tr("Épingler"))
                                    .on_hover_text(tr("Épingler ce garde-fou"))
                                    .clicked()
                                {
                                    choix.push(g.clone());
                                }
                                let lieu = self.lieu(g.feuille, g.garde.cellule);
                                let nom = match &g.libelle {
                                    Some(l) => format!("{l} ({lieu})"),
                                    None => lieu,
                                };
                                if ui.link(nom).on_hover_text(tr("Aller à la cellule")).clicked() {
                                    aller = Some((g.feuille, g.garde.cellule));
                                }
                                ui.label(
                                    self.regle_texte(g.feuille, g.garde.cellule, &g.garde.regle),
                                );
                                ui.label(RichText::new(format!("— {}", self.raison_texte(g))).weak());
                            });
                        }
                    });
                ui.horizontal(|ui| {
                    if ui
                        .button(trf!("Tout épingler ({n})", n = devines.len()))
                        .clicked()
                    {
                        choix = devines.to_vec();
                    }
                    if ui
                        .button(tr("Ne plus proposer"))
                        .on_hover_text(tr("Ne plus afficher la suggestion dans la barre d'état pour ce classeur."))
                        .clicked()
                    {
                        *masquer = true;
                    }
                });
            });
        (choix, aller)
    }

    /// Une borne écrite pour être retapée : « 100 % » pour une cellule en
    /// pourcentage, le nombre sinon.
    fn texte_borne(&self, feuille: usize, cellule: CellRef, x: f64) -> String {
        match self.wb.format(feuille, cellule).number {
            varium_calc::NumberFormat::Percent(_) => format!("{} %", number_text(x * 100.0)),
            _ => number_text(x),
        }
    }

    /// Une borne écrite avec le format de la cellule (« 1 500,00 € », « 100,0 % »).
    fn borne_lisible(&self, feuille: usize, cellule: CellRef, x: f64) -> String {
        self.valeur_lisible(feuille, cellule, &Value::Number(x))
    }

    /// La règle en clair : « jamais négatif », « entre 0 € et 500 € »…
    pub(super) fn regle_texte(&self, feuille: usize, cellule: CellRef, r: &RegleGarde) -> String {
        let b = |x: f64| self.borne_lisible(feuille, cellule, x);
        match *r {
            RegleGarde::Positif => tr("jamais négatif").to_string(),
            RegleGarde::Minimum { valeur } => trf!("au moins {v}", v = b(valeur)),
            RegleGarde::Maximum { valeur } => trf!("au plus {v}", v = b(valeur)),
            RegleGarde::Entre { min, max } => {
                trf!("entre {min} et {max}", min = b(min), max = b(max))
            }
            RegleGarde::Egal { valeur } => trf!("toujours égal à {v}", v = b(valeur)),
        }
    }

    /// Nom lisible d'une cellule gardée : « Solde (B3) », ou l'adresse seule.
    fn nom_garde(&self, a: &AlerteGarde) -> String {
        let lieu = self.lieu(a.feuille, a.garde.cellule);
        match &a.libelle {
            Some(l) => format!("{l} ({lieu})"),
            None => lieu,
        }
    }

    /// « Solde (B3) passerait à −200,00 € (garde-fou : jamais négatif) ».
    pub(super) fn alerte_texte(&self, a: &AlerteGarde, simulee: bool) -> String {
        let nom = self.nom_garde(a);
        let valeur = self.valeur_lisible(a.feuille, a.garde.cellule, &a.apres);
        let regle = self.regle_texte(a.feuille, a.garde.cellule, &a.garde.regle);
        let mut t = if !simulee {
            trf!(
                "{nom} vaut {valeur} (garde-fou : {regle})",
                nom,
                valeur,
                regle
            )
        } else if a.deja {
            trf!(
                "{nom} resterait hors limites : {valeur} (garde-fou : {regle})",
                nom,
                valeur,
                regle
            )
        } else {
            trf!(
                "{nom} passerait à {valeur} (garde-fou : {regle})",
                nom,
                valeur,
                regle
            )
        };
        if !a.garde.note.is_empty() {
            t.push_str(" — ");
            t.push_str(&a.garde.note);
        }
        t
    }

    /// Les garde-fous franchis en ce moment (refaits quand le classeur change).
    pub(super) fn gardes_franchis(&mut self) -> &[AlerteGarde] {
        let g = self.wb.generation();
        if self.franchis.generation != Some(g) {
            self.franchis.alertes = if self.wb.gardes().next().is_some() {
                self.wb.gardes_franchis()
            } else {
                Vec::new()
            };
            self.franchis.generation = Some(g);
        }
        &self.franchis.alertes
    }

    /// Les garde-fous franchis avant une saisie, pour n'annoncer que les nouveaux.
    pub(super) fn gardes_avant_saisie(&mut self) -> Vec<(usize, CellRef)> {
        self.gardes_franchis()
            .iter()
            .map(|a| (a.feuille, a.garde.cellule))
            .collect()
    }

    /// Après une saisie validée : annonce les garde-fous qu'elle vient de franchir.
    pub(super) fn annoncer_gardes(&mut self, avant: &[(usize, CellRef)]) {
        let nouveaux: Vec<AlerteGarde> = self
            .gardes_franchis()
            .iter()
            .filter(|a| !avant.contains(&(a.feuille, a.garde.cellule)))
            .cloned()
            .collect();
        let Some(premier) = nouveaux.first() else {
            return;
        };
        let texte = self.alerte_texte(premier, false);
        let msg = if nouveaux.len() == 1 {
            trf!("Garde-fou franchi : {texte} (Ctrl+Z pour annuler)", texte)
        } else {
            let n = nouveaux.len();
            trf!(
                "{n} garde-fous franchis, dont {texte} (Ctrl+Z pour annuler)",
                n,
                texte
            )
        };
        self.toast = Some((msg, self.now, true));
    }

    /// Pendant la saisie : les garde-fous que la saisie franchirait, calculés sur
    /// l'impact simulé de l'aperçu.
    pub(super) fn gardes_de_l_apercu(&self, impact: &Impact) -> Vec<AlerteGarde> {
        self.wb.gardes_menaces(impact)
    }

    /// Alerte de la barre d'état pendant la saisie : « 🛡 Solde (B3) passerait à… ».
    pub(super) fn alerte_saisie(&mut self, ui: &mut egui::Ui) {
        let Some(premiere) = self.apercu_gardes.first() else {
            return;
        };
        let texte = self.alerte_texte(premiere, true);
        let texte = if self.apercu_gardes.len() > 1 {
            let n = self.apercu_gardes.len() - 1;
            trf!("{texte} (+{n} autres)", texte, n)
        } else {
            texte
        };
        ui.separator();
        let cible = (premiere.feuille, premiere.garde.cellule);
        if ui
            .add(
                egui::Button::new(RichText::new(format!("🛡 {texte}")).color(ROUGE_GARDE).strong())
                    .small()
                    .frame(false),
            )
            .on_hover_text(tr(
                "Cette saisie n'est pas encore validée. Échap pour l'abandonner, Entrée pour la valider quand même.",
            ))
            .clicked()
        {
            // Montrer la cellule gardée (la saisie en cours est abandonnée).
            self.edit = None;
            self.aller_a(cible.0, cible.1);
        }
    }

    /// Pastille de la barre d'état : « 🛡 1 garde-fou franchi ».
    pub(super) fn pastille_gardes(&mut self, ui: &mut egui::Ui) {
        if self.edit.is_some() || self.gardes_franchis().is_empty() {
            return;
        }
        let alertes = self.franchis.alertes.clone();
        let n = alertes.len();
        let texte = if n == 1 {
            tr("1 garde-fou franchi").to_string()
        } else {
            trf!("{n} garde-fous franchis", n)
        };
        ui.separator();
        let survol: Vec<String> = alertes
            .iter()
            .take(5)
            .map(|a| self.alerte_texte(a, false))
            .collect();
        if ui
            .add(egui::Button::new(RichText::new(format!("🛡 {texte}")).color(ROUGE_GARDE)).small())
            .on_hover_text(format!(
                "{}\n\n{}",
                survol.join("\n"),
                tr("Cliquez pour aller à la cellule.")
            ))
            .clicked()
        {
            // Va au suivant après la cellule active, en boucle.
            let i = alertes
                .iter()
                .position(|a| (a.feuille, a.garde.cellule) == (self.sheet, self.cur))
                .map_or(0, |i| (i + 1) % n);
            let a = &alertes[i];
            self.aller_a(a.feuille, a.garde.cellule);
        }
    }

    /// Info-bulle d'une cellule gardée : (franchi, texte).
    pub(super) fn note_garde(&mut self, cell: CellRef) -> Option<(bool, String)> {
        let feuille = self.sheet;
        let g = self.wb.garde(feuille, cell)?.clone();
        let franchi = self
            .gardes_franchis()
            .iter()
            .any(|a| (a.feuille, a.garde.cellule) == (feuille, cell));
        let regle = self.regle_texte(feuille, cell, &g.regle);
        let mut t = if franchi {
            trf!("🛡 Garde-fou franchi : {regle}", regle)
        } else {
            trf!("🛡 Garde-fou : {regle}", regle)
        };
        if !g.note.is_empty() {
            t.push_str(" — ");
            t.push_str(&g.note);
        }
        Some((franchi, t))
    }

    /// Va à une cellule (et à sa feuille).
    fn aller_a(&mut self, feuille: usize, cellule: CellRef) {
        if feuille < self.wb.sheets.len() {
            self.sheet = feuille;
            self.cur = cellule;
            self.anchor = cellule;
            self.voir_cellule = true;
        }
    }

    /// La fenêtre « Garde-fou ».
    pub(super) fn garde_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.garde_dlg.take() else {
            return;
        };
        if d.feuille >= self.wb.sheets.len() {
            return;
        }
        let (feuille, cellule) = (d.feuille, d.cellule);
        let existe = self.wb.garde(feuille, cellule).is_some();
        let mut open = true;
        let mut epingler = false;
        let mut retirer = false;
        let mut fermer = false;
        let mut aller: Option<(usize, CellRef)> = None;
        // La règle telle que saisie (None : borne illisible).
        let regle = match d.choix {
            0 => Some(RegleGarde::Positif),
            1 => lire_borne(&d.a).map(|valeur| RegleGarde::Minimum { valeur }),
            2 => lire_borne(&d.a).map(|valeur| RegleGarde::Maximum { valeur }),
            3 => lire_borne(&d.a)
                .zip(lire_borne(&d.b))
                .map(|(min, max)| RegleGarde::Entre { min, max }),
            _ => lire_borne(&d.a).map(|valeur| RegleGarde::Egal { valeur }),
        };
        let tous: Vec<(usize, GardeFou)> = self.wb.gardes().map(|(s, g)| (s, g.clone())).collect();
        let franchis: Vec<(usize, CellRef)> = self
            .gardes_franchis()
            .iter()
            .map(|a| (a.feuille, a.garde.cellule))
            .collect();
        let devines = self.gardes_devines().to_vec();
        let mut choix_devines: Vec<GardeSuggere> = Vec::new();
        let mut masquer = false;
        crate::tactile::fenetre(egui::Window::new(tr("Garde-fou")), ctx)
            .id(egui::Id::unique("calc-garde-fou"))
            .open(&mut open)
            .default_width(420.0)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-16.0, 130.0))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let lieu = self.lieu(feuille, cellule);
                let nom = match self.wb.libelle(feuille, cellule) {
                    Some(l) => format!("{l} ({lieu})"),
                    None => lieu,
                };
                let valeur = self.wb.value(feuille, cellule);
                let valeur_txt = self.valeur_lisible(feuille, cellule, &valeur);
                ui.label(RichText::new(trf!("Cellule gardée : {nom}", nom)).strong());
                ui.label(trf!("Valeur actuelle : {valeur_txt}", valeur_txt));
                ui.label(
                    RichText::new(tr(
                        "Varium vous prévient pendant la saisie, avant même de valider, si une modification ailleurs dans le classeur ferait franchir cette limite.",
                    ))
                    .weak(),
                );
                ui.add_space(6.0);
                for (i, c) in CHOIX.iter().enumerate() {
                    ui.radio_value(&mut d.choix, i, tr(c));
                }
                ui.add_space(4.0);
                match d.choix {
                    0 => {}
                    3 => {
                        ui.horizontal(|ui| {
                            ui.label(tr("Entre"));
                            ui.add(egui::TextEdit::singleline(&mut d.a).desired_width(110.0));
                            ui.label(tr("et"));
                            ui.add(egui::TextEdit::singleline(&mut d.b).desired_width(110.0));
                        });
                    }
                    _ => {
                        ui.horizontal(|ui| {
                            ui.label(tr("Valeur :"));
                            ui.add(egui::TextEdit::singleline(&mut d.a).desired_width(140.0))
                                .on_hover_text(tr("Un nombre, par exemple 1 500, 12,5 ou 100 %."));
                        });
                    }
                }
                ui.horizontal(|ui| {
                    ui.label(tr("Pourquoi (facultatif) :"));
                    ui.add(
                        egui::TextEdit::singleline(&mut d.note)
                            .hint_text(tr("ex. : le compte ne doit pas être à découvert"))
                            .desired_width(220.0),
                    );
                });
                ui.add_space(4.0);
                match &regle {
                    Some(r) if r.valide() => {
                        let regle_txt = self.regle_texte(feuille, cellule, r);
                        if r.respectee(&valeur) {
                            ui.colored_label(
                                Color32::from_rgb(40, 150, 70),
                                trf!("✔ Respecté en ce moment : {regle_txt}", regle_txt),
                            );
                        } else {
                            ui.colored_label(
                                ROUGE_GARDE,
                                trf!("⚠ Déjà franchi en ce moment : {regle_txt}", regle_txt),
                            );
                        }
                    }
                    _ => {
                        ui.colored_label(
                            ROUGE_GARDE,
                            tr("Tapez un nombre, par exemple 1 500, 12,5 ou 100 %."),
                        );
                    }
                }
                if let Some(e) = &d.erreur {
                    ui.colored_label(ROUGE_GARDE, e);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ok = regle.is_some_and(|r| r.valide());
                    if ui
                        .add_enabled(ok, egui::Button::new(tr("Épingler le garde-fou")))
                        .clicked()
                    {
                        epingler = true;
                    }
                    if existe && ui.button(tr("Retirer le garde-fou")).clicked() {
                        retirer = true;
                    }
                    if ui.button(tr("Fermer")).clicked() {
                        fermer = true;
                    }
                });
                if !devines.is_empty() {
                    ui.separator();
                    let (choix, ou) =
                        self.liste_devines(ui, &devines, d.devines_ouverts, &mut masquer);
                    choix_devines = choix;
                    if ou.is_some() {
                        aller = ou;
                    }
                }
                if !tous.is_empty() {
                    ui.separator();
                    egui::CollapsingHeader::new(trf!(
                        "Tous les garde-fous du classeur ({n})",
                        n = tous.len()
                    ))
                    .id_salt("calc-gardes-tous")
                    .default_open(tous.len() <= 6)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                            for (s, g) in &tous {
                                ui.horizontal_wrapped(|ui| {
                                    let franchi = franchis.contains(&(*s, g.cellule));
                                    let (icone, couleur) = if franchi {
                                        ("⚠", ROUGE_GARDE)
                                    } else {
                                        ("✔", Color32::from_rgb(40, 150, 70))
                                    };
                                    ui.label(RichText::new(icone).color(couleur));
                                    let lieu = self.lieu(*s, g.cellule);
                                    let nom = match self.wb.libelle(*s, g.cellule) {
                                        Some(l) => format!("{l} ({lieu})"),
                                        None => lieu,
                                    };
                                    if ui
                                        .link(nom)
                                        .on_hover_text(tr("Aller à la cellule"))
                                        .clicked()
                                    {
                                        aller = Some((*s, g.cellule));
                                    }
                                    ui.label(
                                        RichText::new(self.regle_texte(*s, g.cellule, &g.regle))
                                            .weak(),
                                    );
                                });
                            }
                        });
                    });
                }
            });
        // Une fois affichée, la liste n'est plus forcée ouverte : on peut la replier.
        d.devines_ouverts = false;
        if masquer {
            self.devines.masques = true;
        }
        if !choix_devines.is_empty() {
            let n = self.epingler_devines(&choix_devines);
            let msg = if n == 1 {
                tr("1 garde-fou épinglé (Ctrl+Z pour annuler)").to_string()
            } else {
                trf!("{n} garde-fous épinglés (Ctrl+Z pour annuler)", n)
            };
            self.toast = Some((msg, self.now, false));
            // La fenêtre suit la cellule active, dont le garde-fou vient peut-être d'arriver.
            self.garde_dlg = None;
            self.ouvrir_garde();
            return;
        }
        if epingler && let Some(regle) = regle {
            self.snapshot();
            let garde = GardeFou {
                cellule,
                regle,
                note: d.note.trim().to_string(),
            };
            if self.wb.poser_garde(feuille, garde) {
                let regle_txt = self.regle_texte(feuille, cellule, &regle);
                let lieu = self.lieu(feuille, cellule);
                self.toast = Some((
                    trf!(
                        "Garde-fou épinglé sur {lieu} : {regle_txt}",
                        lieu,
                        regle_txt
                    ),
                    self.now,
                    false,
                ));
                return;
            }
            self.undo.pop();
            d.erreur =
                Some(tr("Trop de garde-fous sur cette feuille : retirez-en d'abord.").into());
        }
        if retirer {
            self.snapshot();
            self.wb.retirer_garde(feuille, cellule);
            return;
        }
        if let Some((s, c)) = aller {
            self.aller_a(s, c);
            // La fenêtre suit la cellule choisie.
            self.garde_dlg = None;
            self.ouvrir_garde();
            return;
        }
        if open && !fermer {
            self.garde_dlg = Some(d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lire_borne;

    #[test]
    fn bornes() {
        assert_eq!(lire_borne("1 500"), Some(1500.0));
        assert_eq!(lire_borne("12,5"), Some(12.5));
        assert_eq!(lire_borne("100 %"), Some(1.0));
        assert_eq!(lire_borne("-3"), Some(-3.0));
        assert_eq!(lire_borne("abc"), None);
        assert_eq!(lire_borne(""), None);
    }
}
