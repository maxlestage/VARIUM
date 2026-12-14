//! Documents : « Prêt à envoyer… » — un dernier contrôle (champs vides, modifications
//! ou commentaires jamais traités, remarques de révision) puis l'export en PDF sous un
//! nom de fichier propre, sans accents ni espaces ; et, en un clic, le courriel qui
//! l'accompagne (destinataire deviné, objet, message dans la langue du document),
//! ouvert dans la messagerie avec le PDF joint quand le système le permet.
//!
//! Sous-module de `app` : il prolonge `VariumApp`.

use egui::{Color32, RichText};
use varium_core::envoi::{self, Courriel, Point};

use super::{Act, Dialog, Format, VariumApp};
use crate::tr::tr;

/// Le dialogue « Prêt à envoyer » : le contrôle, puis le courriel une fois demandé.
pub(super) struct Saisie {
    pub points: Vec<Point>,
    pub courriel: Option<Courriel>,
    /// Une facture ou un devis : proposer une relance s'il reste sans réponse.
    pub suivre: bool,
    /// L'envoi à suivre (calculé avec le courriel).
    pub envoi: Option<varium_core::relance::Envoi>,
}

impl VariumApp {
    /// Contrôle le document et ouvre le dialogue.
    pub(super) fn ouvrir_envoi(&mut self) {
        let valeurs = self.effective();
        let points = envoi::controler(&self.source, &valeurs, self.page.langue);
        self.etat.courriel = None;
        self.etat.suivi = None;
        self.dialog = Some(Dialog::Envoi(Box::new(Saisie {
            points,
            courriel: None,
            suivre: true,
            envoi: None,
        })));
    }

    /// Le courriel proposé pour accompagner le PDF (iPadOS : la feuille de partage
    /// de l'export propose déjà Mail).
    #[cfg(not(target_os = "ios"))]
    fn preparer_courriel(&self) -> Courriel {
        envoi::courriel(
            &self.title,
            &self.rendered(),
            &self.effective(),
            self.page.langue,
            &self.nom_envoi("pdf"),
            &self.auteur(),
        )
    }

    /// Après l'export du PDF « prêt à envoyer » : ouvre la messagerie si un courriel
    /// attend ce fichier.
    pub(super) fn courriel_apres_export(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        let est_pdf = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        if !est_pdf {
            return;
        }
        let Some(c) = self.etat.courriel.take() else {
            return;
        };
        let suivi = self.etat.suivi.take();
        match ouvrir_messagerie(&c, path) {
            Ok(true) => self.notify(
                ctx,
                tr("Courriel prêt, avec le PDF en pièce jointe").to_string(),
                false,
            ),
            Ok(false) => self.notify(
                ctx,
                tr("Courriel prêt : glissez le PDF du dossier ouvert dans le message").to_string(),
                false,
            ),
            Err(e) => {
                ctx.copy_text(texte_a_copier(&c));
                self.notify(
                ctx,
                trf!("Impossible d'ouvrir la messagerie ({e}) : le message est copié, collez-le dans votre courriel", e),
                true,
            );
            }
        }
        if let Some(e) = suivi {
            self.suivre_envoi(e);
        }
    }

    /// Le nom de fichier proposé pour l'envoi (publipostage compris).
    pub(super) fn nom_envoi(&self, extension: &str) -> String {
        let titre = if self.merge.is_some() {
            format!("{} publipostage", self.title)
        } else {
            self.title.clone()
        };
        envoi::nom_de_fichier(&titre, extension)
    }

    pub(super) fn envoi_dialogue(&mut self, ui: &mut egui::Ui, saisie: &mut Saisie) -> bool {
        let mut garder = true;
        let points = &saisie.points;
        ui.heading(tr("Prêt à envoyer ?"));
        ui.add_space(4.0);
        if points.is_empty() {
            ui.label(
                RichText::new(tr("✔ Rien à signaler : le document est prêt."))
                    .color(Color32::from_rgb(40, 150, 70)),
            );
        } else {
            ui.label(tr(
                "Avant d'envoyer, voici ce que votre destinataire pourrait remarquer :",
            ));
            ui.add_space(4.0);
            for p in points {
                let (icone, couleur) = if p.grave() {
                    ("⚠", Color32::from_rgb(200, 120, 20))
                } else {
                    ("ℹ", Color32::GRAY)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(icone).color(couleur));
                    ui.label(point_texte(p));
                });
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(trf!("Fichier : {nom}", nom = self.nom_envoi("pdf")))
                .small()
                .weak(),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let libelle = if points.iter().any(Point::grave) {
                tr("Exporter en PDF quand même")
            } else {
                tr("Exporter en PDF")
            };
            if ui.button(libelle).clicked() {
                self.queue.push(Act::ExportPropre(Format::Pdf));
                garder = false;
            }
            #[cfg(not(target_os = "ios"))]
            if saisie.courriel.is_none()
                && ui
                    .button(tr("✉ Préparer le courriel…"))
                    .on_hover_text(tr(
                        "Objet et message rédigés d'après le document, destinataire tiré de ses champs",
                    ))
                    .clicked()
            {
                let c = self.preparer_courriel();
                saisie.envoi = self.envoi_a_suivre(&c.a);
                saisie.courriel = Some(c);
            }
            if ui.button(tr("Fermer")).clicked() {
                garder = false;
            }
        });
        if let Some(c) = &mut saisie.courriel {
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new(tr("Courriel")).strong());
            egui::Grid::new("envoi_courriel")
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
                    .desired_rows(8)
                    .desired_width(440.0),
            );
            // Une facture ou un devis : la relance est proposée plus tard.
            if let Some(e) = &saisie.envoi {
                let libelle = match e.genre {
                    varium_core::relance::Genre::Facture => trf!(
                        "🔔 Me proposer de relancer si la facture n'est pas réglée dans {n} jours",
                        n = varium_core::relance::DELAI
                    ),
                    varium_core::relance::Genre::Devis => trf!(
                        "🔔 Me proposer de relancer si le devis reste sans réponse dans {n} jours",
                        n = varium_core::relance::DELAI
                    ),
                };
                ui.checkbox(&mut saisie.suivre, libelle).on_hover_text(tr(
                    "L'accueil vous le rappellera, avec le courriel de relance déjà rédigé (Fichier → Relances…)",
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .button(tr("Exporter le PDF et ouvrir la messagerie"))
                    .on_hover_text(tr(
                        "Choisissez où enregistrer le PDF : la messagerie s'ouvre ensuite avec ce message",
                    ))
                    .clicked()
                {
                    self.etat.courriel = Some(c.clone());
                    self.etat.suivi = saisie
                        .envoi
                        .clone()
                        .filter(|_| saisie.suivre)
                        .map(|mut e| {
                            // L'adresse a pu être corrigée à la main.
                            if e.a != c.a.trim() {
                                e.a = c.a.trim().to_string();
                                e.client = varium_core::relance::client(&self.effective(), &e.a);
                            }
                            e
                        });
                    self.queue.push(Act::ExportPropre(Format::Pdf));
                    garder = false;
                }
                if ui.button(tr("Copier le message")).clicked() {
                    ui.ctx().copy_text(texte_a_copier(c));
                    self.notify(ui.ctx(), tr("Message copié").to_string(), false);
                }
            });
        }
        garder
    }
}

fn point_texte(p: &Point) -> String {
    match p {
        Point::DocumentVide => tr("Le document est vide.").to_string(),
        Point::ChampVide(nom) => trf!(
            "Le champ {champ} n'est pas rempli.",
            champ = format!("{{{{{nom}}}}}")
        ),
        Point::ModificationsEnAttente(n) => trf!(
            "{n} modification(s) proposée(s) attendent d'être acceptées ou refusées.",
            n = n
        ),
        Point::CommentairesEnAttente(n) => {
            trf!(
                "{n} commentaire(s) de relecture restent dans le texte.",
                n = n
            )
        }
        Point::Remarques(n) => trf!(
            "{n} remarque(s) de révision (orthographe, espaces, majuscules…).",
            n = n
        ),
    }
}

/// Objet et message, pour un webmail ou une messagerie qu'on ne sait pas ouvrir.
fn texte_a_copier(c: &Courriel) -> String {
    format!("{}\n\n{}", c.objet, c.corps)
}

/// Ouvre la messagerie sur le courriel. `Ok(true)` : le PDF est joint
/// automatiquement ; `Ok(false)` : le dossier du PDF est ouvert à côté pour le
/// glisser dans le message.
#[cfg(not(target_os = "ios"))]
pub(super) fn ouvrir_messagerie(c: &Courriel, pdf: &std::path::Path) -> std::io::Result<bool> {
    use std::process::Command;
    // Linux et BSD : xdg-email sait joindre le fichier (Thunderbird, Evolution…).
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let mut cmd = Command::new("xdg-email");
        cmd.arg("--utf8")
            .arg("--subject")
            .arg(&c.objet)
            .arg("--body")
            .arg(&c.corps)
            .arg("--attach")
            .arg(pdf);
        if !c.a.trim().is_empty() {
            cmd.arg(c.a.trim());
        }
        if cmd.spawn().is_ok() {
            return Ok(true);
        }
        Command::new("xdg-open").arg(envoi::mailto(c)).spawn()?;
        if let Some(dossier) = pdf.parent() {
            let _ = Command::new("xdg-open").arg(dossier).spawn();
        }
        Ok(false)
    }
    // macOS : le lien mailto ouvre la messagerie choisie ; le Finder montre le PDF.
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(envoi::mailto(c)).spawn()?;
        let _ = Command::new("open").arg("-R").arg(pdf).spawn();
        Ok(false)
    }
    // Windows : rundll32 transmet le lien sans passer par l'interpréteur (les « & »
    // restent intacts) ; l'Explorateur sélectionne le PDF.
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32")
            .arg("url.dll,FileProtocolHandler")
            .arg(envoi::mailto(c))
            .spawn()?;
        let mut select = std::ffi::OsString::from("/select,");
        select.push(pdf.as_os_str());
        let _ = Command::new("explorer").arg(select).spawn();
        Ok(false)
    }
}

/// iPadOS : l'export passe par la feuille de partage, qui propose déjà Mail.
#[cfg(target_os = "ios")]
pub(super) fn ouvrir_messagerie(_c: &Courriel, _pdf: &std::path::Path) -> std::io::Result<bool> {
    Ok(true)
}
