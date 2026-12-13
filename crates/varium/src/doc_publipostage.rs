//! Documents : publipostage « un fichier par destinataire ». Chaque ligne du
//! tableau devient son propre fichier (PDF, DOCX ou ODT) nommé d'après un modèle
//! à champs, le tout dans une archive ZIP ; l'export tourne en tâche de fond
//! (progression, annulation) et signale les lignes incomplètes.
//!
//! Sous-module de `app` : il prolonge `VariumApp`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::RichText;
use varium_core::merge::{self, MergeFormat, MergeOptions, MergeReport};

use super::{TODAY, VariumApp, today, warn};
use crate::tr::tr;

/// Réglages et export en cours.
#[derive(Default)]
pub(super) struct Publipostage {
    /// Modèle du nom des fichiers (`{{nom}} {{prénom}}`).
    pub modele: String,
    pub format: MergeFormat,
    tache: Option<Arc<TacheZip>>,
    /// Bilan du dernier export : lignes incomplètes, expliquées.
    bilan: Option<Vec<String>>,
}

/// L'export en cours : progression, annulation et résultat.
#[derive(Default)]
struct TacheZip {
    progression: Mutex<f32>,
    annule: AtomicBool,
    resultat: Mutex<Option<MergeReport>>,
}

/// Le modèle de nom proposé : les deux premières colonnes du tableau.
pub(super) fn modele_par_defaut(entetes: &[String]) -> String {
    let champs: Vec<String> = entetes
        .iter()
        .map(|h| merge::normalize(h))
        .filter(|h| varium_core::is_valid_name(h))
        .take(2)
        .map(|h| format!("{{{{{h}}}}}"))
        .collect();
    if champs.is_empty() {
        "document {{numero_de_ligne}}".to_string()
    } else {
        champs.join(" ")
    }
}

fn format_libelle(f: MergeFormat) -> &'static str {
    match f {
        MergeFormat::Pdf => "PDF",
        MergeFormat::Docx => tr("Word (.docx)"),
        MergeFormat::Odt => tr("LibreOffice (.odt)"),
    }
}

impl VariumApp {
    /// La section « Un fichier par destinataire (ZIP) » du dialogue du publipostage.
    pub(super) fn publipostage_zip_ui(&mut self, ui: &mut egui::Ui) {
        let Some(m) = &self.merge else {
            return;
        };
        let n = m.sheet.rows.len();
        if self.publipostage.modele.trim().is_empty() {
            self.publipostage.modele = modele_par_defaut(&m.sheet.headers);
        }
        let entetes: Vec<String> = m.sheet.headers.clone();
        ui.separator();
        ui.label(RichText::new(tr("Un fichier par destinataire (ZIP)")).strong());
        let p = &mut self.publipostage;
        let occupe = p.tache.is_some();
        ui.add_enabled_ui(!occupe, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Format"));
                for f in MergeFormat::ALL {
                    ui.selectable_value(&mut p.format, f, format_libelle(f));
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr("Nom des fichiers"));
                ui.add(
                    egui::TextEdit::singleline(&mut p.modele)
                        .desired_width(f32::INFINITY)
                        .hint_text("{{nom}} {{prénom}}"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                for h in entetes.iter().take(8) {
                    let champ = merge::normalize(h);
                    if varium_core::is_valid_name(&champ) && ui.button(h).clicked() {
                        if !p.modele.is_empty() && !p.modele.ends_with(' ') {
                            p.modele.push(' ');
                        }
                        p.modele.push_str(&format!("{{{{{champ}}}}}"));
                    }
                }
            });
        });
        // Exemple : le nom du premier fichier.
        if let Some(m) = &self.merge {
            let mut v = varium_core::Values::default();
            for (k, h) in m.sheet.headers.iter().enumerate() {
                let cell = m.sheet.rows.first().and_then(|r| r.get(k)).cloned();
                v.set(merge::normalize(h), cell.unwrap_or_default());
            }
            v.set("numero_de_ligne", "1");
            let exemple = merge::file_name(
                &self.publipostage.modele,
                &v,
                self.publipostage.format.extension(),
            );
            ui.label(
                RichText::new(trf!("Exemple : {nom}", nom = exemple))
                    .small()
                    .weak(),
            );
        }
        let ctx = ui.ctx().clone();
        match &self.publipostage.tache {
            Some(t) => {
                let f = *t.progression.lock().unwrap_or_else(|e| e.into_inner());
                ui.add(
                    egui::ProgressBar::new(f.clamp(0.0, 1.0))
                        .show_percentage()
                        .desired_width(ui.available_width().min(360.0)),
                );
                if ui.button(tr("Annuler")).clicked() {
                    t.annule.store(true, Ordering::Relaxed);
                }
            }
            None => {
                if ui
                    .button(trf!("Créer l'archive ZIP ({n} fichiers)…", n))
                    .clicked()
                {
                    self.lancer_publipostage_zip(&ctx);
                }
            }
        }
        if let Some(bilan) = &self.publipostage.bilan {
            if bilan.is_empty() {
                ui.label(RichText::new(tr("✔ Toutes les lignes sont complètes.")).small());
            } else {
                ui.label(
                    RichText::new(trf!("Lignes incomplètes : {n}", n = bilan.len()))
                        .small()
                        .color(warn(ui)),
                );
                egui::ScrollArea::vertical()
                    .id_salt("publipostage-bilan")
                    .max_height(120.0)
                    .show(ui, |ui| {
                        for l in bilan {
                            ui.label(RichText::new(l).small());
                        }
                    });
            }
        }
    }

    fn lancer_publipostage_zip(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.merge else {
            return;
        };
        let feuille = m.sheet.clone();
        let source = self.source.clone();
        let mut values = self.values.clone();
        if values.get(TODAY).is_empty() {
            values.set(TODAY, today());
            values
                .types
                .entry(TODAY.into())
                .or_insert(varium_core::VarType::Date);
        }
        let options = MergeOptions {
            values,
            page: self.page.clone(),
            folder: String::new(),
        };
        let format = self.publipostage.format;
        let modele = self.publipostage.modele.clone();
        let vue = self.vue_export();
        let tache = Arc::new(TacheZip::default());
        let t = tache.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let rapport = varium_core::critic::avec_vue(vue, || {
                merge::export_each_with(&source, &feuille, format, &modele, &options, &mut |f| {
                    *t.progression.lock().unwrap_or_else(|e| e.into_inner()) = f;
                    ctx.request_repaint();
                    !t.annule.load(Ordering::Relaxed)
                })
            });
            *t.resultat.lock().unwrap_or_else(|e| e.into_inner()) = Some(rapport);
            ctx.request_repaint();
        });
        self.publipostage.bilan = None;
        self.publipostage.tache = Some(tache);
    }

    /// À chaque image : l'export terminé est enregistré (même dialogue fermé).
    pub(super) fn publipostage_tick(&mut self, ctx: &egui::Context) {
        let Some(t) = self.publipostage.tache.clone() else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
        let Some(rapport) = t.resultat.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        self.publipostage.tache = None;
        let lang = self.page.langue;
        let annule = t.annule.load(Ordering::Relaxed);
        let bilan: Vec<String> = rapport
            .incomplete()
            .map(|f| f.message_in(lang))
            .filter(|m| !m.is_empty())
            .collect();
        let n = rapport.files.len();
        let incompletes = bilan.len();
        self.publipostage.bilan = Some(bilan);
        if annule {
            self.notify(ctx, tr("Export annulé"), false);
            return;
        }
        if n == 0 {
            self.notify(ctx, tr("Aucun fichier produit"), true);
            return;
        }
        self.io.save(
            ctx,
            format!("{}-publipostage.zip", self.base_stem()),
            "application/zip",
            rapport.zip,
            false,
        );
        let mut msg = trf!("{n} fichier(s) dans l'archive", n);
        if incompletes > 0 {
            msg.push_str(" · ");
            msg.push_str(&trf!("{k} ligne(s) incomplète(s)", k = incompletes));
        }
        if rapport.skipped > 0 {
            msg.push_str(" · ");
            msg.push_str(&trf!("{k} ligne(s) ignorée(s)", k = rapport.skipped));
        }
        self.notify(ctx, msg, incompletes > 0);
    }
}

// Les tests restent à la fin du fichier (clippy : items_after_test_module).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nom_des_fichiers_par_defaut() {
        let h = vec!["Nom".to_string(), "Prénom".to_string(), "Ville".to_string()];
        assert_eq!(modele_par_defaut(&h), "{{nom}} {{prenom}}");
        assert_eq!(modele_par_defaut(&[]), "document {{numero_de_ligne}}");
    }
}
