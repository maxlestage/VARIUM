//! Documents : « Relance automatique ». Une facture ou un devis envoyé par courriel
//! avec « Prêt à envoyer » est suivi ; quinze jours plus tard, l'accueil propose
//! « Relancer Marc pour le devis n° 3 ? ». Le dialogue « Relances » prépare le
//! courriel de relance (ou, pour une facture, la lettre « Relance de facture » déjà
//! remplie), permet de marquer l'affaire comme réglée ou de reporter le rappel.
//! La relance est graduée : courtoise, puis ferme (date limite, pénalités de retard),
//! puis dernier avis avant la « Mise en demeure de payer » ; le ton reste modifiable.
//! « Le bon moment pour relancer » : la date de chaque règlement est retenue, et le
//! premier rappel d'une nouvelle facture se cale sur le délai habituel du client
//! (« Marc règle d'habitude en 31 jours : pas d'inquiétude avant le 4 janvier »).
//! « Relevé de compte » : toutes les factures du client sur une page, ouvertes comme
//! un nouveau document (`varium_core::releve`).
//! « Relevé qui part tout seul » : quand le client a au moins deux factures en
//! attente, la relance ferme propose de joindre ce relevé en PDF au courriel, pour
//! qu'il voie d'un coup tout ce qu'il doit et règle en une seule fois.
//! « Un seul virement, une seule ligne » : au moment de « Facture réglée », le
//! montant reçu est demandé ; s'il solde plusieurs factures du client (tout le solde,
//! les plus anciennes, ou la seule combinaison exacte), elles sont toutes marquées
//! réglées à la même date (`varium_core::releve::reglement_recu`).
//! « Le virement qui ne tombe pas juste » : un montant reçu inférieur au reste dû
//! propose « Règlement partiel » (la facture reste suivie pour le reste, que la
//! relance suivante cite au centime près) ou « Écart accepté » (frais bancaires,
//! escompte : la facture est soldée) ; un petit écart choisit d'office la seconde
//! (`varium_core::releve::manque`, `Envoi::encaisser`).
//!
//! Sous-module de `app` : il prolonge `VariumApp`.

use egui::{Color32, RichText};
use varium_core::envoi::Courriel;
use varium_core::relance::{self, Envoi, Genre, Jour, Ton};
use varium_core::releve::{Reglement, Releve};

use super::{Dialog, Pending, VariumApp};
use crate::tr::tr;

/// Le dialogue « Relances » : l'envoi choisi et son courriel de relance.
pub(super) struct Suivi {
    pub choisi: Option<usize>,
    pub courriel: Option<Courriel>,
    pub montrer_clos: bool,
    /// Le ton du courriel préparé (celui que propose la relance graduée au départ).
    pub ton: Ton,
    /// « Réglée quand ? » : la date de règlement en cours de choix (ISO).
    pub reglement: Option<String>,
    /// « Relevé qui part tout seul » : joindre le relevé de compte en PDF au
    /// courriel (proposé d'office à partir de la relance ferme).
    pub joindre: bool,
    /// « Un seul virement, une seule ligne » : le montant reçu, tel que tapé.
    pub recu: String,
    /// Marquer réglées toutes les factures que ce montant solde (proposé d'office).
    pub tout_regler: bool,
    /// « Le virement qui ne tombe pas juste » : accepter l'écart (`Some(true)`) ou
    /// garder la facture suivie pour le reste (`Some(false)`) ; `None` : le choix
    /// proposé d'office selon la taille de l'écart.
    pub ecart: Option<bool>,
}

/// Ce que fait « Valider » sous « Réglée le », selon le montant reçu.
enum Encaissement {
    /// Pas de montant lisible (ou montant inconnu) : la facture est réglée.
    Simple,
    /// Ce virement règle plusieurs factures du client.
    Groupe(Vec<usize>),
    /// Un montant reçu, compté sur la facture ; `solder` : la facture est close même
    /// s'il manque quelque chose (écart accepté).
    Montant { recu: f64, solder: bool },
}

/// Joindre d'office le relevé ? Oui à partir de la relance ferme, quand le client a
/// plusieurs factures en attente (jamais sur iPadOS, où la feuille de partage ne
/// reçoit qu'un fichier à la fois depuis l'export).
fn joindre_d_office(envois: &[Envoi], i: usize, ton: Ton) -> bool {
    cfg!(not(target_os = "ios"))
        && ton != Ton::Courtois
        && varium_core::releve::a_joindre(envois, &envois[i], Jour::aujourdhui()).is_some()
}

/// Le dossier où enregistrer le relevé joint : celui de la facture s'il existe
/// encore, sinon le dossier personnel, sinon le dossier temporaire.
#[cfg(not(target_os = "ios"))]
fn dossier_du_releve(e: &Envoi) -> std::path::PathBuf {
    std::path::Path::new(&e.fichier)
        .parent()
        .filter(|d| !d.as_os_str().is_empty() && d.is_dir())
        .map(std::path::Path::to_path_buf)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(std::path::PathBuf::from)
                .filter(|d| d.is_dir())
        })
        .unwrap_or_else(std::env::temp_dir)
}

/// Le nom d'un ton de relance.
fn nom_ton(t: Ton) -> &'static str {
    match t {
        Ton::Courtois => tr("Courtois"),
        Ton::Ferme => tr("Ferme"),
        Ton::DernierAvis => tr("Dernier avis"),
    }
}

/// Ce que dit le courriel sur ce ton.
fn aide_ton(t: Ton, g: Genre) -> &'static str {
    match (t, g) {
        (Ton::Courtois, _) => tr("Peut-être un simple oubli : un rappel poli"),
        (Ton::Ferme, Genre::Facture) => {
            tr("Une date limite à huit jours et le rappel des pénalités de retard")
        }
        (Ton::Ferme, Genre::Devis) => {
            tr("Le projet est-il toujours d'actualité ? Avec l'offre d'adapter le devis")
        }
        (Ton::DernierAvis, Genre::Facture) => {
            tr("Le dernier rappel avant la mise en demeure de payer")
        }
        (Ton::DernierAvis, Genre::Devis) => {
            tr("Sans réponse dans huit jours, le devis est classé sans suite")
        }
    }
}

/// Ce qui reste dû sur une facture suivie, tel qu'on le tape : « 700,00 » ; le
/// montant entier sans règlement partiel, vide s'il est inconnu.
fn reste_tape(e: &Envoi) -> String {
    match e.reste_du() {
        Some(r) if !e.paiements.is_empty() => varium_core::filters::format_number(r, Some(2)),
        _ => montant_tape(&e.montant),
    }
}

/// Un montant suivi (« 1200 ») tel qu'on le tape : « 1 200,00 » ; vide s'il est
/// inconnu.
fn montant_tape(m: &str) -> String {
    varium_core::filters::parse_number(m)
        .map(|n| varium_core::filters::format_number(n, Some(2)))
        .unwrap_or_default()
}

/// Un montant dans la langue du document : « 1 200,00 € ».
fn en_euros(n: f64, l: varium_core::lang::Lang) -> String {
    varium_core::lang::with_lang(l, || varium_core::filters::format_money(n, "EUR"))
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
        // Après un règlement partiel, le reste dû d'abord.
        match e.reste_du() {
            Some(r) if !e.clos && !e.paiements.is_empty() => s.push_str(&trf!(
                "reste {reste} sur {m}",
                reste = en_euros(r, e.langue),
                m
            )),
            _ => s.push_str(&m),
        }
    }
    if e.relances > 0 {
        s.push_str(" · ");
        s.push_str(&trf!("déjà relancé {n} fois", n = e.relances));
    }
    s
}

/// « Marc règle d'habitude en 31 jours (2 factures) » ; « Léa répond d'habitude en
/// 5 jours (3 devis) ».
pub(crate) fn habitude_texte(e: &Envoi, h: relance::Habitude) -> String {
    match e.genre {
        Genre::Facture => trf!(
            "{client} règle d'habitude en {n} jours ({m} factures)",
            client = e.client,
            n = h.jours,
            m = h.reglements
        ),
        Genre::Devis => trf!(
            "{client} répond d'habitude en {n} jours ({m} devis)",
            client = e.client,
            n = h.jours,
            m = h.reglements
        ),
    }
}

/// « Le client qui ralentit » : retard inhabituel pour ce client, ou délais de
/// règlement qui s'allongent ; `None` si rien ne sort de l'ordinaire.
pub(crate) fn alerte(envois: &[Envoi], e: &Envoi, aujourdhui: Jour) -> Option<String> {
    if e.clos {
        return None;
    }
    if let Some(h) = relance::retard_inhabituel(envois, e, aujourdhui) {
        return Some(trf!(
            "retard inhabituel : {client} règle d'habitude en {n} jours",
            client = e.client,
            n = h.jours
        ));
    }
    relance::ralentit(envois, e).map(|[a, b, c]| {
        trf!(
            "{client} paie de plus en plus tard ({a} → {b} → {c} jours)",
            client = e.client,
            a,
            b,
            c
        )
    })
}

impl VariumApp {
    /// Les envois en attente au-delà des quinze jours ordinaires mais dont le client
    /// règle d'habitude plus tard, pour l'accueil : (indice, « Marc règle d'habitude
    /// en 31 jours : pas d'inquiétude avant le 4 janvier 2027 »).
    pub fn relances_sereines(&self) -> Vec<(usize, String)> {
        relance::sans_inquietude(&self.prefs.relances, Jour::aujourdhui())
            .into_iter()
            .map(|(i, h, rappel)| {
                let e = &self.prefs.relances[i];
                let message = trf!(
                    "{habitude} : pas d'inquiétude pour {doc} avant le {date}",
                    habitude = habitude_texte(e, h),
                    doc = designation(e),
                    date = rappel.en_lettres(crate::tr::lang())
                );
                (i, message)
            })
            .collect()
    }

    /// Les relances à faire aujourd'hui, pour l'accueil : (indice, question, détails).
    pub fn relances_dues(&self) -> Vec<(usize, String, String)> {
        let j = Jour::aujourdhui();
        relance::a_relancer(&self.prefs.relances, j)
            .into_iter()
            .map(|i| {
                let e = &self.prefs.relances[i];
                let mut d = details(e, j);
                if let Some(a) = alerte(&self.prefs.relances, e, j) {
                    d = format!("{d} · ⚠ {a}");
                }
                (i, question(e), d)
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
        let ton = choisi.map_or(Ton::Courtois, |i| relance::ton(&self.prefs.relances[i]));
        let joindre = choisi.is_some_and(|i| joindre_d_office(&self.prefs.relances, i, ton));
        let courriel = choisi.map(|i| self.courriel_de_relance(i, ton, joindre));
        self.dialog = Some(Dialog::Relances(Box::new(Suivi {
            choisi,
            courriel,
            montrer_clos: false,
            ton,
            reglement: None,
            joindre,
            recu: String::new(),
            tout_regler: true,
            ecart: None,
        })));
    }

    /// Ouvre le relevé de compte d'un client comme nouveau document, dans la langue de
    /// ses factures (Ctrl+Z ramène le document précédent).
    pub(super) fn ouvrir_releve(&mut self, ctx: &egui::Context, r: &Releve, aujourdhui: Jour) {
        let mut p = varium_core::project::Project::new(
            r.titre(),
            r.source(&self.auteur(), aujourdhui),
            &varium_core::render::Values::default(),
        );
        p.page = self.page.clone();
        p.page.langue = r.langue;
        self.load(p);
        let mut message = trf!(
            "Relevé de compte de {client} : {n} factures · Ctrl+Z pour revenir",
            client = r.client,
            n = r.lignes.len()
        );
        if r.sans_montant() > 0 {
            message.push_str(" · ");
            message.push_str(&trf!(
                "montant introuvable pour {n} facture(s)",
                n = r.sans_montant()
            ));
        }
        self.notify(ctx, message, false);
    }

    /// Le courriel de relance de l'envoi `i` sur le ton `ton` ; avec `joindre`, il
    /// annonce le relevé de compte joint.
    fn courriel_de_relance(&self, i: usize, ton: Ton, joindre: bool) -> Courriel {
        let aujourdhui = Jour::aujourdhui();
        let e = &self.prefs.relances[i];
        let mut c = relance::courriel(e, ton, &self.auteur(), aujourdhui);
        if joindre
            && let Some(r) = varium_core::releve::a_joindre(&self.prefs.relances, e, aujourdhui)
        {
            r.annoncer(&mut c, e.langue);
        }
        c
    }

    /// Le relevé de compte en PDF, dans la langue de ses factures et avec la mise en
    /// page du document ouvert (comme « Relevé de compte » dans l'éditeur).
    #[cfg(not(target_os = "ios"))]
    fn pdf_du_releve(&self, r: &Releve, aujourdhui: Jour) -> Vec<u8> {
        let mut page = self.page.clone();
        page.langue = r.langue;
        let source = r.source(&self.auteur(), aujourdhui);
        let doc =
            varium_core::export::prepare(&source, &varium_core::render::Values::default(), &page);
        varium_core::pdf::pdf(
            &r.titre(),
            &[doc],
            &page,
            &crate::fonts::pdf_fonts(page.font),
        )
    }

    /// Enregistre le relevé de compte du client de l'envoi `i` en PDF, à côté de la
    /// facture : le chemin du fichier, ou le message d'erreur à montrer.
    #[cfg(not(target_os = "ios"))]
    fn enregistrer_releve(&self, i: usize) -> Result<std::path::PathBuf, String> {
        let aujourdhui = Jour::aujourdhui();
        let e = &self.prefs.relances[i];
        let r = varium_core::releve::a_joindre(&self.prefs.relances, e, aujourdhui)
            .ok_or_else(|| tr("Ce client n'a plus plusieurs factures en attente.").to_string())?;
        let chemin = dossier_du_releve(e).join(r.nom_de_fichier(aujourdhui));
        std::fs::write(&chemin, self.pdf_du_releve(&r, aujourdhui)).map_err(|err| {
            trf!(
                "Impossible d'enregistrer le relevé de compte {f} : {e}",
                f = chemin.display(),
                e = err
            )
        })?;
        Ok(chemin)
    }

    /// « ✉ Ouvrir la messagerie » avec le relevé joint : le PDF est enregistré puis
    /// la messagerie s'ouvre avec la pièce jointe quand le système le permet (sinon
    /// le dossier du PDF s'ouvre à côté). `false` si rien n'a pu partir.
    #[cfg(not(target_os = "ios"))]
    fn envoyer_avec_releve(&mut self, ctx: &egui::Context, i: usize, c: &Courriel) -> bool {
        let chemin = match self.enregistrer_releve(i) {
            Ok(p) => p,
            Err(m) => {
                self.notify(ctx, m, true);
                return false;
            }
        };
        match super::envoi::ouvrir_messagerie(c, &chemin) {
            Ok(true) => self.notify(
                ctx,
                tr("Courriel de relance prêt, avec le relevé de compte en pièce jointe")
                    .to_string(),
                false,
            ),
            Ok(false) => self.notify(
                ctx,
                tr("Courriel de relance prêt : glissez le relevé de compte du dossier ouvert dans le message")
                    .to_string(),
                false,
            ),
            Err(err) => {
                ctx.copy_text(format!("{}\n\n{}", c.objet, c.corps));
                self.notify(
                    ctx,
                    trf!(
                        "Impossible d'ouvrir la messagerie ({e}) : le message est copié et le relevé enregistré dans {f}",
                        e = err,
                        f = chemin.display()
                    ),
                    true,
                );
            }
        }
        true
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
        // Le rappel se cale, s'il est connu, sur le délai habituel du client.
        let h = relance::habitude(&self.prefs.relances, &e);
        relance::ajouter(&mut self.prefs.relances, e);
        let Some(e) = self.prefs.relances.last() else {
            return;
        };
        let date = Jour::depuis_iso(&e.rappel_le)
            .map(|j| j.en_lettres(crate::tr::lang()))
            .unwrap_or_default();
        let mut message = trf!(
            "Varium vous proposera de relancer {client} le {date}",
            client = e.client,
            date
        );
        if let Some(h) = h {
            message = format!("{} — {message}", habitude_texte(e, h));
        }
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
                "Les factures et devis envoyés avec « Prêt à envoyer » sont suivis : Varium propose de relancer {n} jours plus tard, ou au délai habituel du client quand il le connaît.",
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
                            let mut t =
                                match (e.delai_de_reglement(), Jour::depuis_iso(&e.regle_le)) {
                                    (Some(n), Some(j)) => trf!(
                                        "réglé le {date}, en {n} jours",
                                        date = j.en_lettres(crate::tr::lang()),
                                        n
                                    ),
                                    _ => tr("réglé").to_string(),
                                };
                            if let Some(x) = e.ecart_accepte() {
                                t.push_str(" · ");
                                t.push_str(&trf!(
                                    "écart de {m} accepté",
                                    m = en_euros(x, e.langue)
                                ));
                            }
                            t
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
            s.reglement = None;
            s.recu.clear();
            s.ecart = None;
            s.ton = relance::ton(&self.prefs.relances[i]);
            s.joindre = joindre_d_office(&self.prefs.relances, i, s.ton);
            s.courriel = Some(self.courriel_de_relance(i, s.ton, s.joindre));
        }
        ui.horizontal_wrapped(|ui| {
            if self.prefs.relances.iter().any(|e| e.clos) {
                ui.checkbox(&mut s.montrer_clos, tr("Montrer les affaires réglées"));
            }
            if self
                .prefs
                .relances
                .iter()
                .any(|e| e.genre == Genre::Facture)
                && ui
                    .small_button(tr("🏆 Bilan de l'année"))
                    .on_hover_text(tr(
                        "Chiffre et délai de règlement par client, meilleur payeur, clients à surveiller, et un remerciement tout prêt pour les plus fidèles",
                    ))
                    .clicked()
            {
                // Le bilan remplace ce dialogue.
                self.ouvrir_bilan(None);
            }
        });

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
        // Le client qui ralentit : un changement d'habitude se signale tôt.
        if let Some(a) = alerte(&self.prefs.relances, &e, aujourdhui) {
            ui.label(
                RichText::new(format!("⚠ {a}"))
                    .color(Color32::from_rgb(200, 120, 20))
                    .strong(),
            )
            .on_hover_text(tr(
                "Un client d'habitude ponctuel qui tarde, ou qui paie de plus en plus tard, traverse parfois une difficulté de trésorerie : un appel aimable vaut souvent mieux qu'un rappel écrit.",
            ));
        }
        // Le bon moment pour relancer : ce que l'on sait des habitudes du client.
        if let Some(h) = relance::habitude(&self.prefs.relances, &e) {
            let mut texte = format!("💡 {}", habitude_texte(&e, h));
            if !e.clos && e.relances == 0 {
                texte.push_str(" — ");
                texte.push_str(tr("le premier rappel est calé sur ce délai"));
            }
            ui.label(RichText::new(texte).color(Color32::from_rgb(40, 120, 170)))
                .on_hover_text(tr(
                    "Varium retient la date de chaque règlement marqué « Facture réglée » : le premier rappel des factures suivantes tombe quelques jours après le délai habituel du client, plutôt qu'au bout de quinze jours.",
                ));
        }
        // La relance graduée : le ton proposé, modifiable.
        let propose = relance::ton(&e);
        if !e.clos && propose != Ton::Courtois {
            let message = match (propose, e.genre) {
                (Ton::DernierAvis, Genre::Facture) => tr(
                    "Les relances sont restées sans effet : Varium prépare le dernier rappel avant la mise en demeure.",
                ),
                (Ton::DernierAvis, Genre::Devis) => tr(
                    "Toujours pas de réponse : Varium prépare un dernier message, poli, qui classe le devis sans suite.",
                ),
                _ => tr("Deuxième relance : Varium prépare un courriel plus ferme."),
            };
            ui.label(RichText::new(message).color(Color32::from_rgb(200, 120, 20)));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Ton :"));
            for t in Ton::TOUS {
                let mut nom = nom_ton(t).to_string();
                if t == propose && !e.clos {
                    nom.push_str(" ✓");
                }
                if ui
                    .selectable_label(s.ton == t, nom)
                    .on_hover_text(aide_ton(t, e.genre))
                    .clicked()
                    && s.ton != t
                {
                    s.ton = t;
                    s.joindre = joindre_d_office(&self.prefs.relances, i, t);
                    s.courriel = Some(self.courriel_de_relance(i, t, s.joindre));
                }
            }
        });
        if e.genre == Genre::Facture && s.ton != Ton::Courtois {
            ui.label(
                RichText::new(tr(
                    "Les pénalités de retard et l'indemnité forfaitaire ne s'appliquent qu'entre professionnels : retirez la phrase si votre client est un particulier.",
                ))
                .small()
                .weak(),
            );
        }
        // « Relevé qui part tout seul » : plusieurs factures en attente chez ce client.
        #[cfg(not(target_os = "ios"))]
        if let Some(r) = varium_core::releve::a_joindre(&self.prefs.relances, &e, aujourdhui) {
            let mut libelle = trf!(
                "📎 Joindre le relevé de compte ({n} factures en attente",
                n = r.en_attente()
            );
            if r.du() > 0.0 {
                let du = varium_core::lang::with_lang(r.langue, || {
                    varium_core::filters::format_money(r.du(), "EUR")
                });
                libelle.push_str(&format!(", {du}"));
            }
            libelle.push(')');
            if ui
                .checkbox(&mut s.joindre, libelle)
                .on_hover_text(trf!(
                    "{client} voit d'un coup tout ce qu'il doit et peut tout régler en une seule fois : le relevé est enregistré en PDF à côté de la facture et joint au courriel",
                    client = e.client
                ))
                .changed()
                && let Some(c) = &mut s.courriel
            {
                if s.joindre {
                    r.annoncer(c, e.langue);
                } else {
                    let phrase = format!("\n\n{}", r.phrase_jointe(e.langue));
                    c.corps = c.corps.replace(&phrase, "");
                }
            }
        }
        let ton = s.ton;
        let joindre = s.joindre;
        let c = s
            .courriel
            .get_or_insert_with(|| self.courriel_de_relance(i, ton, joindre));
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
                #[cfg(not(target_os = "ios"))]
                let parti = if joindre {
                    self.envoyer_avec_releve(ui.ctx(), i, &c)
                } else {
                    ui.ctx()
                        .open_url(egui::OpenUrl::same_tab(varium_core::envoi::mailto(&c)));
                    self.notify(ui.ctx(), tr("Courriel de relance prêt").to_string(), false);
                    true
                };
                #[cfg(target_os = "ios")]
                let parti = {
                    ui.ctx()
                        .open_url(egui::OpenUrl::same_tab(varium_core::envoi::mailto(&c)));
                    self.notify(ui.ctx(), tr("Courriel de relance prêt").to_string(), false);
                    true
                };
                if parti {
                    self.prefs.relances[i].relancee(aujourdhui);
                    garder = false;
                }
            }
            if ui.button(tr("Copier le message")).clicked() {
                ui.ctx().copy_text(format!("{}\n\n{}", c.objet, c.corps));
                // Le relevé d'abord : il montre les relances faites avant celle-ci,
                // comme avec « Ouvrir la messagerie ».
                #[cfg(not(target_os = "ios"))]
                let (message, erreur) = if joindre {
                    match self.enregistrer_releve(i) {
                        Ok(p) => (
                            trf!(
                                "Message copié ; relevé de compte enregistré dans {f}, à joindre au courriel",
                                f = p.display()
                            ),
                            false,
                        ),
                        Err(m) => (m, true),
                    }
                } else {
                    (tr("Message copié").to_string(), false)
                };
                #[cfg(target_os = "ios")]
                let (message, erreur) = (tr("Message copié").to_string(), false);
                self.prefs.relances[i].relancee(aujourdhui);
                self.notify(ui.ctx(), message, erreur);
            }
            let (bouton, aide) = if ton == Ton::DernierAvis {
                (
                    tr("📮 Mise en demeure…"),
                    tr("La lettre « Mise en demeure de payer », déjà remplie avec les champs de la facture : à envoyer en recommandé avec accusé de réception"),
                )
            } else {
                (
                    tr("📝 Lettre de relance…"),
                    tr("La lettre « Relance de facture », déjà remplie avec les champs de la facture : vérifiez les réponses"),
                )
            };
            if e.genre == Genre::Facture
                && ui.button(bouton).on_hover_text(aide).clicked()
                && let Some((m, reponses)) = relance::lettre(&e, ton, aujourdhui)
            {
                self.prefs.relances[i].relancee(aujourdhui);
                self.dialog = Some(Dialog::Assistant(Box::new(
                    super::modeles::Assistant::avec_reponses(m, reponses),
                )));
                garder = false;
            }
        });
        // « Réglée quand ? » : le virement arrive souvent avant qu'on y pense.
        if !e.clos
            && let Some(date) = &mut s.reglement
        {
            let mut valider = false;
            let mut annuler = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(match e.genre {
                    Genre::Facture => tr("Réglée le :"),
                    Genre::Devis => tr("Réponse reçue le :"),
                });
                for (nom, jours) in [
                    (tr("Aujourd'hui"), 0),
                    (tr("Hier"), 1),
                    (tr("Il y a une semaine"), 7),
                ] {
                    let iso = aujourdhui.plus(-jours).iso();
                    if ui.selectable_label(*date == iso, nom).clicked() {
                        *date = iso;
                    }
                }
                if let Ok(mut d) = date.parse::<jiff::civil::Date>() {
                    let avant = d;
                    ui.add(
                        egui_extras::DatePickerButton::new(&mut d)
                            .id_salt("relance_reglement")
                            .format("%d/%m/%Y")
                            .calendar_week(false),
                    );
                    if d != avant {
                        *date = d.to_string();
                    }
                }
                if ui.button(tr("✔ Valider")).clicked() {
                    valider = true;
                }
                if ui.button(tr("Annuler")).clicked() {
                    annuler = true;
                }
            });
            ui.label(
                RichText::new(tr(
                    "La date sert à apprendre le délai habituel du client : le premier rappel de ses prochaines factures s'y cale.",
                ))
                .small()
                .weak(),
            );
            // « Un seul virement, une seule ligne » : le client a d'autres factures
            // en attente ; le montant reçu dit lesquelles il vient de régler.
            let jour = Jour::depuis_iso(date).unwrap_or(aujourdhui);
            let encaissement = self.montant_recu(ui, i, s);
            if valider {
                match encaissement {
                    Encaissement::Groupe(v) => {
                        for &j in &v {
                            self.prefs.relances[j].regler_le(jour, aujourdhui);
                        }
                        self.notify(
                            ui.ctx(),
                            trf!(
                                "{n} factures de {client} marquées réglées",
                                n = v.len(),
                                client = e.client
                            ),
                            false,
                        );
                    }
                    Encaissement::Montant { recu, solder } => {
                        let f = &mut self.prefs.relances[i];
                        f.encaisser(recu, jour, aujourdhui, solder);
                        let message = if !f.clos {
                            let date = Jour::depuis_iso(&f.rappel_le)
                                .map(|j| j.en_lettres(crate::tr::lang()))
                                .unwrap_or_default();
                            Some(trf!(
                                "Règlement partiel noté : il reste {reste} à régler. Varium vous proposera de relancer {client} le {date}",
                                reste = en_euros(f.reste_du().unwrap_or_default(), f.langue),
                                client = f.client,
                                date
                            ))
                        } else {
                            f.ecart_accepte().map(|x| {
                                trf!(
                                    "Facture réglée, écart de {m} accepté",
                                    m = en_euros(x, f.langue)
                                )
                            })
                        };
                        if let Some(m) = message {
                            self.notify(ui.ctx(), m, false);
                        }
                    }
                    Encaissement::Simple => self.prefs.relances[i].regler_le(jour, aujourdhui),
                }
                s.choisi = None;
                s.courriel = None;
                s.reglement = None;
                return garder;
            }
            if annuler {
                s.reglement = None;
            }
        }
        ui.horizontal_wrapped(|ui| {
            if !e.clos
                && s.reglement.is_none()
                && ui
                    .button(match e.genre {
                        Genre::Facture => tr("✔ Facture réglée"),
                        Genre::Devis => tr("✔ Devis accepté ou refusé"),
                    })
                    .on_hover_text(tr(
                        "Ne plus proposer de relance pour cet envoi ; la date est retenue pour connaître les habitudes du client",
                    ))
                    .clicked()
            {
                s.reglement = Some(aujourdhui.iso());
                s.recu = reste_tape(&e);
                s.tout_regler = true;
                s.ecart = None;
            }
            if !e.clos && ui.button(tr("⏰ Rappeler dans 7 jours")).clicked() {
                self.prefs.relances[i].reporter(aujourdhui, 7);
                s.choisi = None;
                s.courriel = None;
            }
            if e.clos && ui.button(tr("Suivre à nouveau")).clicked() {
                self.prefs.relances[i].rouvrir(aujourdhui);
            }
            // Le relevé de compte : toutes les factures du client sur une page.
            if let Some(r) = varium_core::releve::releve(&self.prefs.relances, &e, aujourdhui)
                && ui
                    .button(tr("📄 Relevé de compte"))
                    .on_hover_text(trf!(
                        "Toutes les factures de {client} sur une page : réglées avec leur date, en attente avec leur ancienneté, et le reste à payer — à joindre à la relance ou à imprimer",
                        client = r.client
                    ))
                    .clicked()
            {
                self.ouvrir_releve(ui.ctx(), &r, aujourdhui);
                garder = false;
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

    /// Sous « Réglée le » : le montant reçu (déjà rempli avec ce qui reste dû), avec
    /// « Cette facture » et, quand le client en a d'autres en attente, « Tout le
    /// solde » en un clic.
    /// - « Un seul virement, une seule ligne » : un montant qui solde plusieurs
    ///   factures du client les marque toutes réglées (case cochée d'office) ;
    /// - « Le virement qui ne tombe pas juste » : un montant inférieur au reste dû
    ///   propose « Règlement partiel » ou « Écart accepté ».
    fn montant_recu(&self, ui: &mut egui::Ui, i: usize, s: &mut Suivi) -> Encaissement {
        let envois = &self.prefs.relances;
        let e = &envois[i];
        let (Genre::Facture, Some(du)) = (e.genre, e.reste_du()) else {
            return Encaissement::Simple;
        };
        let solde = varium_core::releve::solde_en_attente(envois, i);
        let lu = |recu: &str| varium_core::releve::montant_saisi(recu);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Montant reçu :"));
            ui.add(
                egui::TextEdit::singleline(&mut s.recu)
                    .desired_width(110.0)
                    .hint_text(tr("montant du virement")),
            )
            .on_hover_text(tr(
                "Le montant réellement reçu : s'il couvre plusieurs factures de ce client, Varium les reconnaît ; s'il en manque, Varium propose un règlement partiel ou d'accepter l'écart",
            ));
            let cette = if e.paiements.is_empty() {
                trf!("Cette facture ({m})", m = en_euros(du, e.langue))
            } else {
                trf!("Le reste dû ({m})", m = en_euros(du, e.langue))
            };
            if ui
                .selectable_label(lu(&s.recu).is_some_and(|r| (r - du).abs() < 0.005), cette)
                .clicked()
            {
                s.recu = reste_tape(e);
            }
            if let Some(solde) = solde
                && ui
                    .selectable_label(
                        lu(&s.recu).is_some_and(|r| (r - solde).abs() < 0.005),
                        trf!("Tout le solde ({m})", m = en_euros(solde, e.langue)),
                    )
                    .on_hover_text(tr(
                        "Le client a réglé toutes ses factures en attente d'un seul virement",
                    ))
                    .clicked()
            {
                s.recu = varium_core::filters::format_number(solde, Some(2));
                s.tout_regler = true;
            }
        });
        if !e.paiements.is_empty() {
            ui.label(
                RichText::new(trf!(
                    "Déjà reçu sur cette facture : {m}",
                    m = en_euros(e.deja_recu(), e.langue)
                ))
                .small()
                .weak(),
            );
        }
        let Some(recu) = lu(&s.recu) else {
            return Encaissement::Simple;
        };
        let bleu = Color32::from_rgb(40, 120, 170);
        let orange = Color32::from_rgb(200, 120, 20);
        if solde.is_some()
            && let Reglement::Plusieurs(v) = varium_core::releve::reglement_recu(envois, i, recu)
        {
            let numeros: Vec<String> = v
                .iter()
                .map(|&j| envois[j].numero.trim())
                .filter(|n| !n.is_empty())
                .map(|n| trf!("n° {n}", n))
                .collect();
            let mut libelle = trf!(
                "💡 Ce virement règle {n} factures de {client} : les marquer toutes réglées",
                n = v.len(),
                client = e.client
            );
            if !numeros.is_empty() {
                libelle.push_str(&format!(" ({})", numeros.join(", ")));
            }
            ui.checkbox(&mut s.tout_regler, RichText::new(libelle).color(bleu))
                .on_hover_text(tr(
                    "Le montant reçu est exactement la somme de ces factures : elles sont marquées réglées à la même date, et le client n'est plus relancé pour aucune",
                ));
            if s.tout_regler {
                return Encaissement::Groupe(v);
            }
            return Encaissement::Montant {
                recu: recu.min(du),
                solder: true,
            };
        }
        // Le virement qui ne tombe pas juste.
        if let Some(m) = varium_core::releve::manque(e, recu) {
            let reste = en_euros(m.reste, e.langue);
            ui.label(
                RichText::new(trf!(
                    "Il manque {reste} par rapport à ce qui est dû.",
                    reste
                ))
                .color(orange),
            );
            let mut solder = s.ecart.unwrap_or(m.petit);
            ui.radio_value(
                &mut solder,
                false,
                trf!(
                    "Règlement partiel : la facture reste suivie pour les {reste} restants",
                    reste
                ),
            )
            .on_hover_text(tr(
                "Un acompte ou un paiement en plusieurs fois : la prochaine relance (courriel ou lettre) réclame le reste exact et remercie pour ce qui a été reçu",
            ));
            ui.radio_value(
                &mut solder,
                true,
                trf!(
                    "Écart accepté : la facture est soldée malgré les {reste} manquants",
                    reste
                ),
            )
            .on_hover_text(tr(
                "Frais bancaires retenus, escompte pour paiement rapide, arrondi : on ne réclame pas la différence",
            ));
            if m.petit {
                ui.label(
                    RichText::new(tr(
                        "Petit écart : souvent des frais bancaires ou un arrondi.",
                    ))
                    .small()
                    .weak(),
                );
            }
            // Le choix d'office suit la frappe ; seul un clic de l'utilisateur le fige.
            if solder != s.ecart.unwrap_or(m.petit) {
                s.ecart = Some(solder);
            }
            return Encaissement::Montant { recu, solder };
        }
        if let Some(x) = varium_core::releve::trop_percu(e, recu) {
            let message = if solde.is_some() {
                tr("Ce montant ne correspond à aucune combinaison des factures en attente : seule cette facture sera marquée réglée.").to_string()
            } else {
                trf!(
                    "Ce montant dépasse de {m} ce qui est dû : la facture sera marquée réglée.",
                    m = en_euros(x, e.langue)
                )
            };
            ui.label(RichText::new(message).small().color(orange));
            return Encaissement::Montant {
                recu: du,
                solder: true,
            };
        }
        Encaissement::Montant { recu, solder: true }
    }
}
