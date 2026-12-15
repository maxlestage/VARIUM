//! Classeur : « La facture qui se numérote ».
//!
//! Dans un classeur de factures, la cellule « N° de facture » est reconnue
//! (six langues, moteur [`varium_calc::Workbook::proposer_numero`]). À
//! l'ouverture d'un modèle ou d'une ancienne facture, un bandeau propose le
//! numéro qui suit le dernier classeur enregistré et la date du jour ; un
//! numéro qui a déjà servi dans un autre classeur est signalé. Chaque
//! enregistrement retient le numéro dans un petit registre gardé d'une séance
//! à l'autre.
//!
//! Sous-module de `calc_ui` : il prolonge `CalcApp`.

use std::collections::HashSet;

use egui::{Align2, RichText};
use varium_calc::{NumberFormat, PropositionNumero, RegistreFactures, Value};

use super::CalcApp;
use crate::tr::tr;

/// Clé d'enregistrement du registre des numéros de facture.
pub(super) const FACTURES_KEY: &str = "varium.calc.factures";

/// État de « La facture qui se numérote ».
#[derive(Default)]
pub(super) struct NumeroFacture {
    /// Numéros enregistrés (gardés d'une séance à l'autre).
    pub(super) registre: RegistreFactures,
    /// Ce qui est proposé pour le classeur ouvert.
    proposition: Option<PropositionNumero>,
    /// « Non merci » : (classeur, numéro écrit) à ne plus signaler pendant la séance.
    refuses: HashSet<(String, String)>,
}

impl NumeroFacture {
    /// Lit le registre enregistré et oublie les fichiers qui n'existent plus.
    pub(super) fn charger(storage: Option<&dyn eframe::Storage>) -> Self {
        let mut registre = storage
            .and_then(|s| eframe::get_value::<RegistreFactures>(s, FACTURES_KEY))
            .unwrap_or_default();
        registre.oublier_absents(|c| std::path::Path::new(c).exists());
        Self {
            registre,
            ..Self::default()
        }
    }
}

/// L'année en cours.
fn annee() -> i32 {
    varium_calc::serial_to_ymd(varium_calc::today_serial()).map_or(2026, |(a, _, _)| a)
}

/// Nom court d'un classeur enregistré (le nom du fichier, sans dossier ni extension).
fn nom_court(classeur: &str) -> String {
    let nom = std::path::Path::new(classeur).file_name().map_or_else(
        || classeur.to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    match nom.strip_suffix(".varium-calc.json") {
        Some(court) if !court.is_empty() => court.to_string(),
        _ => nom,
    }
}

impl CalcApp {
    /// Le fichier du classeur ouvert, tel que le registre le retient.
    fn classeur_courant(&self) -> Option<String> {
        self.path.as_ref().map(|p| p.display().to_string())
    }

    /// Cherche ce que « La facture qui se numérote » peut proposer.
    pub(super) fn verifier_numero(&mut self) {
        let classeur = self.classeur_courant();
        let p = self
            .wb
            .proposer_numero(&self.numeros.registre, classeur.as_deref(), annee());
        self.numeros.proposition = p.filter(|p| {
            !self
                .numeros
                .refuses
                .contains(&(classeur.clone().unwrap_or_default(), p.actuel.clone()))
        });
    }

    /// Après une saisie : on ne revérifie que si elle touche le numéro ou son
    /// intitulé (ou en crée un).
    pub(super) fn numero_apres_saisie(&mut self) {
        match self.wb.numero_de_facture() {
            Some(c)
                if c.sheet == self.sheet
                    && (c.numero == self.cur
                        || c.intitule == self.cur
                        || c.date == Some(self.cur)) =>
            {
                self.verifier_numero();
            }
            _ => {}
        }
    }

    /// Le classeur vient d'être enregistré : son numéro rejoint le registre.
    pub(super) fn retenir_numero(&mut self) {
        let Some(classeur) = self.classeur_courant() else {
            return;
        };
        if let Some(c) = self.wb.numero_de_facture() {
            let numero = self.wb.numero_ecrit(&c);
            self.numeros
                .registre
                .retenir(&numero, &classeur, varium_calc::today_serial());
        }
        self.verifier_numero();
    }

    /// Bandeau « La facture qui se numérote ».
    pub(super) fn numero_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.numeros.proposition else {
            return;
        };
        // Un seul bandeau à la fois : les propositions liées à la saisie passent avant.
        if self.presente.is_some()
            || self.flash.is_some()
            || self.complete.is_some()
            || self.suite.is_some()
        {
            return;
        }
        let propose = p.propose.clone();
        let message = if let Some(d) = &p.deja {
            let numero = p.actuel.clone();
            let fichier = nom_court(&d.classeur);
            if d.le > 0.0 {
                let date = varium_calc::format_value(&Value::Number(d.le), NumberFormat::Date);
                trf!(
                    "⚠ Le n° {numero} a déjà servi : « {fichier} », enregistré le {date}.",
                    numero,
                    fichier,
                    date
                )
            } else {
                trf!(
                    "⚠ Le n° {numero} a déjà servi : « {fichier} ».",
                    numero,
                    fichier
                )
            }
        } else if let Some(d) = &p.dernier {
            let dernier = d.numero.clone();
            trf!(
                "💡 Nouvelle facture ? Le dernier numéro enregistré est {dernier}.",
                dernier
            )
        } else {
            tr("💡 Nouvelle année : le numéro de facture peut repartir à 1.").to_string()
        };
        let detail = if p.date_du_jour {
            tr(
                "La date de la facture sera celle d'aujourd'hui, et ne changera plus quand on rouvrira la facture.",
            )
        } else {
            tr("Ainsi aucun numéro n'est sauté ni répété.")
        };
        let mut prendre = false;
        let mut fermer = false;
        egui::Area::new(egui::Id::unique("calc-facture-numero"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -150.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(message).on_hover_text(detail);
                        let bouton = if p.date_du_jour {
                            trf!("Prendre le n° {propose} et la date du jour", propose)
                        } else {
                            trf!("Prendre le n° {propose}", propose)
                        };
                        if ui
                            .button(RichText::new(bouton).strong())
                            .on_hover_text(tr("Une seule étape d'annulation (Ctrl+Z)"))
                            .clicked()
                        {
                            prendre = true;
                        }
                        if ui
                            .button(tr("Non merci"))
                            .on_hover_text(tr(
                                "Ne plus le proposer pour ce classeur pendant cette séance",
                            ))
                            .clicked()
                        {
                            fermer = true;
                        }
                    });
                });
            });
        if prendre && let Some(p) = self.numeros.proposition.take() {
            self.commit();
            self.snapshot();
            self.wb.prendre_numero(&p, varium_calc::today_serial());
            let numero = p.propose.clone();
            self.sheet = p.cellule.sheet;
            self.cur = p.cellule.numero;
            self.anchor = self.cur;
            self.toast = Some((
                trf!("N° {numero} pris (Ctrl+Z pour annuler)", numero),
                self.now,
                false,
            ));
        } else if fermer && let Some(p) = self.numeros.proposition.take() {
            let classeur = self.classeur_courant().unwrap_or_default();
            self.numeros.refuses.insert((classeur, p.actuel));
        }
    }
}
