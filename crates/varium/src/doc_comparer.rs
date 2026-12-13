//! Documents : « Fichier → Comparer avec… ». Le document choisi (Varium, Word,
//! OpenDocument, texte) est comparé au document ouvert ; les différences
//! deviennent des marques de révision, acceptées ou refusées une à une dans le
//! panneau « Modifications », et un PDF de comparaison peut être exporté.
//!
//! Sous-module de `app` : il prolonge `VariumApp`.

use egui::RichText;
use varium_core::comparer::{CompareOptions, Comparison, compare_with};
use varium_core::{Project, import};

use super::{Dialog, Inspector, VariumApp, today};
use crate::files;
use crate::tr::tr;

/// Ce que montre le dialogue « Comparer avec… ».
pub(super) struct Comparaison {
    /// Nom du fichier choisi.
    nom: String,
    /// Sa source Varium.
    autre: String,
    /// Le fichier choisi est la version d'origine (sinon la version révisée).
    choisi_ancien: bool,
    resultat: Comparison,
}

/// La source Varium d'un fichier ouvert pour la comparaison.
fn source_du_fichier(nom: &str, contenu: &str) -> Result<String, String> {
    if crate::io::is_office_text(nom) || contenu.starts_with("PK\u{3}\u{4}") {
        let octets = crate::io::octets(contenu);
        return import::importer(nom, &octets).map(|i| i.source);
    }
    if files::is_project_file(nom) {
        return Project::from_json(contenu)
            .map(|p| p.source)
            .or_else(|e| Project::recuperer(contenu).map(|(p, _)| p.source).ok_or(e));
    }
    Ok(contenu.to_string())
}

impl VariumApp {
    fn options_comparaison(&self) -> CompareOptions {
        CompareOptions {
            author: self.auteur(),
            date: today(),
            lang: self.page.langue,
        }
    }

    fn comparer(&self, c: &Comparaison) -> Comparison {
        let o = self.options_comparaison();
        if c.choisi_ancien {
            compare_with(&c.autre, &self.source, &o)
        } else {
            compare_with(&self.source, &c.autre, &o)
        }
    }

    /// Le fichier à comparer vient d'être lu.
    pub(super) fn ouvrir_comparaison(&mut self, ctx: &egui::Context, nom: &str, contenu: &str) {
        match source_du_fichier(nom, contenu) {
            Ok(autre) => {
                let resultat = compare_with(&self.source, &autre, &self.options_comparaison());
                let c = Comparaison {
                    nom: nom.to_string(),
                    autre,
                    choisi_ancien: false,
                    resultat,
                };
                self.dialog = Some(Dialog::Comparer(Box::new(c)));
            }
            Err(e) => self.notify(ctx, trf!("Comparaison impossible : {e}", e), true),
        }
    }

    /// Le dialogue « Comparer avec… » ; `false` pour le fermer.
    pub(super) fn comparer_dialogue(&mut self, ui: &mut egui::Ui, c: &mut Comparaison) -> bool {
        let lang = crate::tr::lang();
        let ctx = ui.ctx().clone();
        ui.heading(trf!("Comparer avec « {nom} »", nom = c.nom));
        let avant = c.choisi_ancien;
        ui.radio_value(
            &mut c.choisi_ancien,
            false,
            trf!("« {nom} » est la version révisée", nom = c.nom),
        );
        ui.radio_value(
            &mut c.choisi_ancien,
            true,
            trf!("« {nom} » est la version d'origine", nom = c.nom),
        );
        if c.choisi_ancien != avant {
            c.resultat = self.comparer(c);
        }
        ui.add_space(4.0);
        let s = &c.resultat.summary;
        if s.is_identical() {
            ui.label(RichText::new(tr("Les deux documents sont identiques.")).strong());
        } else {
            ui.label(RichText::new(s.text(lang)).strong());
            ui.label(
                RichText::new(tr(
                    "« Afficher les modifications » remplace le texte par la version révisée où chaque différence est une modification suivie, à accepter ou refuser dans le panneau « Modifications » (Ctrl+Z pour revenir).",
                ))
                .small()
                .weak(),
            );
        }
        ui.add_space(6.0);
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !s.is_identical(),
                    egui::Button::new(tr("Afficher les modifications")),
                )
                .clicked()
            {
                self.prendre_version(varium_core::versions::Motif::Avant, "Comparer avec…");
                self.history.cut = true;
                self.source = c.resultat.critic.clone();
                let n = self.source.chars().count();
                self.sel = (0, 0.min(n));
                self.pending_sel = Some(self.sel);
                self.prefs.inspector = Inspector::Suivi;
                self.prefs.fields_panel = true;
                self.inspecteur_ouvert = true;
                self.notify(&ctx, s.text(lang), false);
                keep = false;
            }
            if ui.button(tr("PDF de comparaison")).clicked() {
                let pdf = c.resultat.redline_pdf(
                    &self.title,
                    &self.effective(),
                    &self.page,
                    &crate::fonts::pdf_fonts(self.page.font),
                );
                self.io.save(
                    &ctx,
                    format!("{}-comparaison.pdf", self.file_stem()),
                    "application/pdf",
                    pdf,
                    false,
                );
            }
            if ui.button(tr("Fermer")).clicked() {
                keep = false;
            }
        });
        keep
    }
}
