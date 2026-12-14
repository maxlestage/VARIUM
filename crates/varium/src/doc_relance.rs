//! Documents : « Relance automatique ». Une facture ou un devis envoyé par courriel
//! avec « Prêt à envoyer » est suivi ; quinze jours plus tard, l'accueil propose
//! « Relancer Marc pour le devis n° 3 ? ». Le dialogue « Relances » prépare le
//! courriel de relance (ou, pour une facture, la lettre « Relance de facture » déjà
//! remplie), permet de marquer l'affaire comme réglée ou de reporter le rappel.
//!
//! Sous-module de `app` : il prolonge `VariumApp`.

use egui::{Color32, RichText};
use varium_core::envoi::Courriel;
use varium_core::relance::{self, Envoi, Genre, Jour};

use super::{Dialog, Pending, VariumApp};
use crate::tr::tr;

/// Le dialogue « Relances » : l'envoi choisi et son courriel de relance.
pub(super) struct Suivi {
    pub choisi: Option<usize>,
    pub courriel: Option<Courriel>,
    pub montrer_clos: bool,
}

/// « la facture n° 3 », « le devis » : le document suivi, dans la langue de
/// l'interface.
pub(crate) fn designation(e: &Envoi) -> String {
    match (e.genre, e.numero.is_empty()) {
        (Genre::Facture, false) => trf!("la facture n° {n}", n = e.numero),
        (Genre::Facture, true) => tr("la facture").to_string(),
        (Genre::Devis, false) => trf!("le devis n° {n}", n = e.numero),
        (Genre::Devis, true) => tr("le devis").to_string(),
    }
}

/// « Relancer Marc pour la facture n° 3 ? »
pub(crate) fn question(e: &Envoi) -> String {
    trf!(
        "Relancer {client} pour {doc} ?",
        client = e.client,
        doc = designation(e)
    )
}

/// « Envoyée il y a 16 jours · 1 200,00 € · déjà relancée 1 fois »
pub(crate) fn details(e: &Envoi, aujourdhui: Jour) -> String {
    let mut s = trf!(
        "envoyé il y a {n} jours",
        n = e.jours_depuis_envoi(aujourdhui)
    );
    if !e.montant.is_empty() {
        let m = varium_core::lang::with_lang(e.langue, || {
            varium_core::filters::apply_one(&e.montant, "money", None)
        });
        s.push_str(" · ");
        s.push_str(&m);
    }
    if e.relances > 0 {
        s.push_str(" · ");
        s.push_str(&trf!("déjà relancé {n} fois", n = e.relances));
    }
    s
}

impl VariumApp {
    /// Les relances à faire aujourd'hui, pour l'accueil : (indice, question, détails).
    pub fn relances_dues(&self) -> Vec<(usize, String, String)> {
        let j = Jour::aujourdhui();
        relance::a_relancer(&self.prefs.relances, j)
            .into_iter()
            .map(|i| {
                let e = &self.prefs.relances[i];
                (i, question(e), details(e, j))
            })
            .collect()
    }

    /// Ouvre le dialogue « Relances » (sur l'envoi `choisi` s'il est donné).
    pub fn ouvrir_relances(&mut self, choisi: Option<usize>) {
        let choisi = choisi
            .filter(|&i| i < self.prefs.relances.len())
            .or_else(|| {
                relance::a_relancer(&self.prefs.relances, Jour::aujourdhui())
                    .first()
                    .copied()
            });
        let courriel = choisi.map(|i| self.courriel_de_relance(i));
        self.dialog = Some(Dialog::Relances(Box::new(Suivi {
            choisi,
            courriel,
            montrer_clos: false,
        })));
    }

    fn courriel_de_relance(&self, i: usize) -> Courriel {
        relance::courriel(&self.prefs.relances[i], &self.auteur())
    }

    /// L'envoi à suivre si le courriel préparé accompagne une facture ou un devis
    /// (iPadOS : la feuille de partage remplace le courriel préparé).
    #[cfg(not(target_os = "ios"))]
    pub(super) fn envoi_a_suivre(&self, a: &str) -> Option<Envoi> {
        let docs = self.rendered();
        let texte = varium_core::export::text(&docs);
        let fichier = self
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        relance::suivre(
            &self.title,
            &texte,
            &self.effective(),
            self.page.langue,
            a,
            &fichier,
            Jour::aujourdhui(),
        )
    }

    /// Le courriel est parti : la facture ou le devis entre dans le suivi.
    pub(super) fn suivre_envoi(&mut self, e: Envoi) {
        let date = Jour::depuis_iso(&e.rappel_le)
            .map(|j| j.en_lettres(crate::tr::lang()))
            .unwrap_or_default();
        let message = trf!(
            "Varium vous proposera de relancer {client} le {date}",
            client = e.client,
            date
        );
        relance::ajouter(&mut self.prefs.relances, e);
        if let Some(t) = &mut self.toast {
            t.0 = format!("{} — {message}", t.0);
        }
    }

    pub(super) fn relances_dialogue(&mut self, ui: &mut egui::Ui, s: &mut Suivi) -> bool {
        let mut garder = true;
        let aujourdhui = Jour::aujourdhui();
        ui.heading(tr("Relances"));
        ui.label(
            RichText::new(trf!(
                "Les factures et devis envoyés avec « Prêt à envoyer » sont suivis : Varium propose de relancer {n} jours plus tard.",
                n = relance::DELAI
            ))
            .weak(),
        );
        ui.add_space(6.0);
        if self.prefs.relances.is_empty() {
            ui.label(tr(
                "Aucun envoi suivi pour l'instant. Envoyez une facture ou un devis avec Fichier → Prêt à envoyer… puis « Préparer le courriel ».",
            ));
        }
        // La liste : à relancer, puis en attente, puis (sur demande) les affaires closes.
        let mut ordre: Vec<usize> = (0..self.prefs.relances.len()).collect();
        ordre.sort_by_key(|&i| {
            let e = &self.prefs.relances[i];
            (
                e.clos,
                !e.a_relancer(aujourdhui),
                Jour::depuis_iso(&e.rappel_le),
            )
        });
        let mut choix = None;
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for &i in &ordre {
                    let e = &self.prefs.relances[i];
                    if e.clos && !s.montrer_clos {
                        continue;
                    }
                    let (icone, couleur) = if e.clos {
                        ("✔", Color32::from_rgb(40, 150, 70))
                    } else if e.a_relancer(aujourdhui) {
                        ("🔔", Color32::from_rgb(200, 120, 20))
                    } else {
                        ("⏳", Color32::GRAY)
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icone).color(couleur));
                        let libelle = format!("{} — {}", e.client, designation(e));
                        if ui
                            .selectable_label(s.choisi == Some(i), libelle)
                            .on_hover_text(&e.a)
                            .clicked()
                        {
                            choix = Some(i);
                        }
                        let etat = if e.clos {
                            tr("réglé").to_string()
                        } else if e.a_relancer(aujourdhui) {
                            details(e, aujourdhui)
                        } else {
                            let date = Jour::depuis_iso(&e.rappel_le)
                                .map(|j| j.en_lettres(crate::tr::lang()))
                                .unwrap_or_default();
                            trf!("rappel le {date}", date)
                        };
                        ui.label(RichText::new(etat).small().weak());
                    });
                }
            });
        if let Some(i) = choix {
            s.choisi = Some(i);
            s.courriel = Some(self.courriel_de_relance(i));
        }
        if self.prefs.relances.iter().any(|e| e.clos) {
            ui.checkbox(&mut s.montrer_clos, tr("Montrer les affaires réglées"));
        }

        let Some(i) = s.choisi.filter(|&i| i < self.prefs.relances.len()) else {
            ui.add_space(6.0);
            if ui.button(tr("Fermer")).clicked() {
                garder = false;
            }
            return garder;
        };
        ui.add_space(6.0);
        ui.separator();
        let e = self.prefs.relances[i].clone();
        ui.label(RichText::new(question(&e)).size(17.0).strong());
        ui.label(RichText::new(details(&e, aujourdhui)).weak());
        let c = s
            .courriel
            .get_or_insert_with(|| self.courriel_de_relance(i));
        ui.add_space(4.0);
        egui::Grid::new("relance_courriel")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(tr("À :"));
                ui.add(
                    egui::TextEdit::singleline(&mut c.a)
                        .hint_text(tr("adresse du destinataire"))
                        .desired_width(360.0),
                );
                ui.end_row();
                ui.label(tr("Objet :"));
                ui.add(egui::TextEdit::singleline(&mut c.objet).desired_width(360.0));
                ui.end_row();
            });
        ui.add(
            egui::TextEdit::multiline(&mut c.corps)
                .desired_rows(7)
                .desired_width(440.0),
        );
        let c = c.clone();
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("✉ Ouvrir la messagerie"))
                .on_hover_text(tr(
                    "Le courriel de relance s'ouvre dans votre messagerie ; le prochain rappel est repoussé",
                ))
                .clicked()
            {
                ui.ctx()
                    .open_url(egui::OpenUrl::same_tab(varium_core::envoi::mailto(&c)));
                self.prefs.relances[i].relancee(aujourdhui);
                self.notify(ui.ctx(), tr("Courriel de relance prêt").to_string(), false);
                garder = false;
            }
            if ui.button(tr("Copier le message")).clicked() {
                ui.ctx().copy_text(format!("{}\n\n{}", c.objet, c.corps));
                self.prefs.relances[i].relancee(aujourdhui);
                self.notify(ui.ctx(), tr("Message copié").to_string(), false);
            }
            if e.genre == Genre::Facture
                && ui
                    .button(tr("📝 Lettre de relance…"))
                    .on_hover_text(tr(
                        "La lettre « Relance de facture », déjà remplie avec les champs de la facture : vérifiez les réponses",
                    ))
                    .clicked()
                && let Some((m, reponses)) = relance::lettre(&e, aujourdhui)
            {
                self.prefs.relances[i].relancee(aujourdhui);
                self.dialog = Some(Dialog::Assistant(Box::new(
                    super::modeles::Assistant::avec_reponses(m, reponses),
                )));
                garder = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if !e.clos
                && ui
                    .button(match e.genre {
                        Genre::Facture => tr("✔ Facture réglée"),
                        Genre::Devis => tr("✔ Devis accepté ou refusé"),
                    })
                    .on_hover_text(tr("Ne plus proposer de relance pour cet envoi"))
                    .clicked()
            {
                self.prefs.relances[i].clos = true;
                s.choisi = None;
                s.courriel = None;
            }
            if !e.clos && ui.button(tr("⏰ Rappeler dans 7 jours")).clicked() {
                self.prefs.relances[i].reporter(aujourdhui, 7);
                s.choisi = None;
                s.courriel = None;
            }
            if e.clos && ui.button(tr("Suivre à nouveau")).clicked() {
                self.prefs.relances[i].clos = false;
                self.prefs.relances[i].reporter(aujourdhui, relance::DELAI);
            }
            let fichier = std::path::PathBuf::from(&e.fichier);
            if !e.fichier.is_empty()
                && fichier.exists()
                && ui
                    .button(tr("📂 Ouvrir le document"))
                    .on_hover_text(&e.fichier)
                    .clicked()
            {
                self.guard(ui.ctx(), Pending::Recent(e.fichier.clone()));
                garder = false;
            }
            if ui
                .button(tr("🗑 Ne plus suivre"))
                .on_hover_text(tr("Retirer cet envoi de la liste"))
                .clicked()
            {
                self.prefs.relances.remove(i);
                s.choisi = None;
                s.courriel = None;
            }
            if ui.button(tr("Fermer")).clicked() {
                garder = false;
            }
        });
        garder
    }
}
