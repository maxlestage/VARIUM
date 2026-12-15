//! « Le client de l'année » : le bilan des factures suivies, client par client, pour
//! une année (`varium_core::bilan`) — chiffre facturé, déjà réglé, délai moyen —, avec
//! le meilleur payeur, les clients à surveiller (relevé de compte et suivi en un clic)
//! et les plus fidèles, à qui une lettre ou un courriel de remerciement est préparé
//! dans la langue de leurs factures.
//!
//! Proposé à l'accueil à partir du 15 décembre et tout le mois de janvier, jusqu'à ce
//! qu'il soit ouvert ; toujours accessible par Fichier → Bilan de l'année….

use eframe::egui::{self, Color32, RichText};
use varium_core::bilan::{self, Bilan, Client, Vigilance};
use varium_core::relance::Jour;

use super::{Dialog, VariumApp};
use crate::tr::tr;

/// Le dialogue « Bilan de l'année » : l'année montrée.
pub(super) struct BilanUi {
    pub annee: i32,
}

/// Un montant en euros, mis en forme dans la langue de l'interface.
fn euros(n: f64) -> String {
    varium_core::lang::with_lang(crate::tr::lang(), || {
        varium_core::filters::format_money(n, "EUR")
    })
}

/// « facture n° 3 en attente depuis 64 jours », « délais qui s'allongent (10 → 18
/// → 27 jours) ».
fn vigilance_texte(v: &Vigilance) -> String {
    match v {
        Vigilance::Attente { numero, jours } if numero.is_empty() => {
            trf!("facture en attente depuis {n} jours", n = jours)
        }
        Vigilance::Attente { numero, jours } => trf!(
            "facture n° {numero} en attente depuis {n} jours",
            numero,
            n = jours
        ),
        Vigilance::Ralentit([a, b, c]) => {
            trf!("délais qui s'allongent ({a} → {b} → {c} jours)", a, b, c)
        }
    }
}

/// Le résumé d'une année en une ligne : « 12 facture(s) · 5 client(s) · 18 400,00 €
/// facturés ».
fn resume(b: &Bilan) -> String {
    trf!(
        "{n} facture(s) · {c} client(s) · {montant} facturés",
        n = b.factures(),
        c = b.clients.len(),
        montant = euros(b.facture())
    )
}

impl VariumApp {
    /// La ligne du bilan à l'accueil (année, message), entre le 15 décembre et la fin
    /// de janvier, tant que le bilan de cette année n'a pas été ouvert.
    pub fn bilan_a_l_accueil(&self) -> Option<(i32, String)> {
        let aujourdhui = Jour::aujourdhui();
        let annee = bilan::annee_a_proposer(aujourdhui)?;
        if self.prefs.bilan_vu == annee {
            return None;
        }
        let b = bilan::bilan(&self.prefs.relances, annee, aujourdhui)?;
        Some((
            annee,
            trf!("Votre année {annee} : {resume}", annee, resume = resume(&b)),
        ))
    }

    /// Ouvre le bilan de l'`annee` (par défaut : celle à proposer, sinon la plus
    /// récente qui a des factures, sinon l'année en cours).
    pub fn ouvrir_bilan(&mut self, annee: Option<i32>) {
        let aujourdhui = Jour::aujourdhui();
        let annees = bilan::annees(&self.prefs.relances);
        let annee = annee
            .or_else(|| bilan::annee_a_proposer(aujourdhui).filter(|a| annees.contains(a)))
            .or_else(|| annees.first().copied())
            .unwrap_or_else(|| bilan::annee_a_proposer(aujourdhui).unwrap_or(2026));
        if bilan::annee_a_proposer(aujourdhui) == Some(annee) {
            self.prefs.bilan_vu = annee;
        }
        self.dialog = Some(Dialog::Bilan(BilanUi { annee }));
    }

    /// Ouvre la lettre de remerciement à `c` comme nouveau document, dans sa langue.
    fn lettre_de_remerciement(&mut self, ctx: &egui::Context, c: &Client, annee: i32) {
        let (titre, source) = bilan::lettre(c, annee, &self.auteur(), Jour::aujourdhui());
        let mut p = varium_core::project::Project::new(
            titre,
            source,
            &varium_core::render::Values::default(),
        );
        p.page = self.page.clone();
        p.page.langue = c.langue;
        self.load(p);
        self.notify(
            ctx,
            trf!(
                "Lettre de remerciement à {client} · Fichier → Prêt à envoyer… pour l'envoyer · Ctrl+Z pour revenir",
                client = c.client
            ),
            false,
        );
    }

    /// Les boutons d'un client fidèle : lettre et courriel de remerciement.
    fn boutons_remerciement(&mut self, ui: &mut egui::Ui, c: &Client, annee: i32) -> bool {
        let mut garder = true;
        if ui
            .small_button(tr("✉ Lettre de remerciement"))
            .on_hover_text(tr(
                "Une lettre de remerciement déjà rédigée dans la langue du client s'ouvre comme nouveau document",
            ))
            .clicked()
        {
            self.lettre_de_remerciement(ui.ctx(), c, annee);
            garder = false;
        }
        if !c.a.is_empty()
            && ui
                .small_button(tr("📧 Courriel"))
                .on_hover_text(trf!(
                    "Le même remerciement, prêt dans votre messagerie, pour {a}",
                    a = c.a
                ))
                .clicked()
        {
            let m = bilan::remerciement(c, annee, &self.auteur(), Jour::aujourdhui());
            ui.ctx()
                .open_url(egui::OpenUrl::same_tab(varium_core::envoi::mailto(&m)));
            self.notify(
                ui.ctx(),
                trf!(
                    "Courriel de remerciement à {client} prêt",
                    client = c.client
                ),
                false,
            );
        }
        garder
    }

    pub(super) fn bilan_dialogue(&mut self, ui: &mut egui::Ui, s: &mut BilanUi) -> bool {
        let mut garder = true;
        let aujourdhui = Jour::aujourdhui();
        ui.heading(tr("Bilan de l'année"));
        ui.label(
            RichText::new(tr(
                "Vos factures suivies, client par client : qui a le plus travaillé avec vous, qui règle vite, et qui surveiller.",
            ))
            .weak(),
        );
        ui.add_space(6.0);
        let mut annees = bilan::annees(&self.prefs.relances);
        if !annees.contains(&s.annee) {
            annees.push(s.annee);
            annees.sort_unstable_by(|a, b| b.cmp(a));
        }
        ui.horizontal(|ui| {
            ui.label(tr("Année"));
            egui::ComboBox::from_id_salt("bilan-annee")
                .selected_text(s.annee.to_string())
                .show_ui(ui, |ui| {
                    for a in &annees {
                        ui.selectable_value(&mut s.annee, *a, a.to_string());
                    }
                });
        });
        ui.add_space(6.0);
        let Some(b) = bilan::bilan(&self.prefs.relances, s.annee, aujourdhui) else {
            ui.label(trf!(
                "Aucune facture suivie en {annee}. Les factures envoyées avec Fichier → Prêt à envoyer… apparaissent ici.",
                annee = s.annee
            ));
            ui.add_space(8.0);
            return !ui.button(tr("Fermer")).clicked();
        };
        ui.label(RichText::new(resume(&b)).strong());
        let mut ligne = trf!("{montant} déjà réglés", montant = euros(b.regle()));
        if let Some(d) = b.delai_moyen() {
            ligne.push_str(" · ");
            ligne.push_str(&trf!("délai moyen de règlement : {n} jours", n = d));
        }
        ui.label(ligne);
        if b.sans_montant > 0 {
            ui.label(
                RichText::new(trf!(
                    "montant introuvable pour {n} facture(s)",
                    n = b.sans_montant
                ))
                .small()
                .weak(),
            );
        }
        ui.add_space(8.0);

        if let Some(i) = b.meilleur_payeur() {
            let c = &b.clients[i];
            ui.label(
                RichText::new(trf!(
                    "🥇 Meilleur payeur : {client}, en {n} jours en moyenne",
                    client = c.client,
                    n = c.delai_moyen.unwrap_or_default()
                ))
                .color(Color32::from_rgb(40, 150, 70)),
            );
        }
        let fideles = b.fideles();
        if !fideles.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(tr("💛 Les plus fidèles")).strong());
            for &i in &fideles {
                let c = b.clients[i].clone();
                ui.horizontal_wrapped(|ui| {
                    ui.label(trf!(
                        "{client} — {n} facture(s), {montant}",
                        client = c.client,
                        n = c.factures,
                        montant = euros(c.facture)
                    ));
                    if !self.boutons_remerciement(ui, &c, b.annee) {
                        garder = false;
                    }
                });
            }
        }
        let surveiller = b.a_surveiller();
        if !surveiller.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr("⚠ À surveiller"))
                    .strong()
                    .color(Color32::from_rgb(200, 120, 20)),
            );
            for &i in &surveiller {
                let c = &b.clients[i];
                let Some(v) = &c.vigilance else { continue };
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{} : {}", c.client, vigilance_texte(v)));
                    let e = self.prefs.relances[c.derniere].clone();
                    if let Some(r) =
                        varium_core::releve::releve(&self.prefs.relances, &e, aujourdhui)
                        && ui
                            .small_button(tr("📄 Relevé de compte"))
                            .on_hover_text(tr(
                                "Toutes les factures du client sur une page, avec le reste à payer",
                            ))
                            .clicked()
                    {
                        self.ouvrir_releve(ui.ctx(), &r, aujourdhui);
                        garder = false;
                    }
                    if ui
                        .small_button(tr("🔔 Suivi"))
                        .on_hover_text(tr("Ouvrir le suivi des relances sur cet envoi"))
                        .clicked()
                    {
                        // Le suivi des relances remplace ce dialogue.
                        self.ouvrir_relances(Some(c.derniere));
                    }
                });
            }
        }

        ui.add_space(8.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("bilan-clients")
                    .striped(true)
                    .num_columns(6)
                    .show(ui, |ui| {
                        for t in [
                            tr("Client"),
                            tr("Factures"),
                            tr("Facturé"),
                            tr("Réglé"),
                            tr("Reste à payer"),
                            tr("Délai moyen"),
                        ] {
                            ui.label(RichText::new(t).strong());
                        }
                        ui.end_row();
                        for c in &b.clients {
                            ui.label(&c.client).on_hover_text(&c.a);
                            ui.label(c.factures.to_string());
                            ui.label(euros(c.facture));
                            ui.label(euros(c.regle));
                            let du = c.du();
                            if du > 0.0 {
                                ui.label(
                                    RichText::new(euros(du)).color(Color32::from_rgb(200, 120, 20)),
                                );
                            } else {
                                ui.label("—");
                            }
                            ui.label(
                                c.delai_moyen
                                    .map_or("—".to_string(), |d| trf!("{n} jours", n = d)),
                            );
                            ui.end_row();
                        }
                    });
            });
        ui.add_space(6.0);
        if ui.button(tr("Fermer")).clicked() {
            garder = false;
        }
        garder
    }
}
