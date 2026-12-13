//! Documents : numérotation et renvois. « Insertion → Légende… » pose une
//! légende numérotée (`Plan du site {#fig:plan}`, `{#tab:…}`, `$$ … $$ {#eq:…}`),
//! « Insertion → Renvoi… » un renvoi qui suit la numérotation (`{@fig:plan}`,
//! `{@fig:plan|page}`…). Voir `varium_core::renvois`.
//!
//! Sous-module de `app` : il prolonge `VariumApp`.

use egui::RichText;
use varium_core::export;
use varium_core::renvois::{Ancre, Genre};

use super::{VariumApp, err};
use crate::tr::{n_, tr};

/// Genres d'une légende : (préfixe, nom affiché).
const GENRES: [(&str, &str); 3] = [
    ("fig", n_("Figure")),
    ("tab", n_("Tableau")),
    ("eq", n_("Équation")),
];

/// Ce que contient le dialogue « Légende… ».
pub(super) struct Legende {
    /// Indice dans [`GENRES`].
    genre: usize,
    texte: String,
    nom: String,
    /// Le nom suit le texte tant qu'on ne l'a pas changé.
    nom_auto: bool,
    /// Étiquettes déjà posées (`fig:plan`…).
    existants: Vec<String>,
}

/// Ce que contient le dialogue « Renvoi… ».
pub(super) struct Renvoi {
    ancres: Vec<Ancre>,
    choix: Option<usize>,
    /// 0 : « figure 3 », 1 : numéro de page, 2 : titre, 3 : numéro seul.
    forme: usize,
    majuscule: bool,
}

/// Un nom d'étiquette tiré d'un texte : `Plan du site` → `plan-du-site`.
pub(super) fn nom_depuis(texte: &str) -> String {
    let mut s = String::new();
    for c in varium_core::merge::normalize(texte).chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
        if s.len() >= 32 {
            break;
        }
    }
    s.trim_matches('-').to_string()
}

/// Rend `base` unique parmi les étiquettes `genre:…` existantes.
pub(super) fn nom_unique(genre: &str, base: &str, existants: &[String]) -> String {
    let pris = |n: &str| existants.iter().any(|e| *e == format!("{genre}:{n}"));
    let base = if base.is_empty() {
        let k = existants
            .iter()
            .filter(|e| e.starts_with(&format!("{genre}:")))
            .count();
        (k + 1).to_string()
    } else {
        base.to_string()
    };
    if !pris(&base) {
        return base;
    }
    (2..)
        .map(|k| format!("{base}-{k}"))
        .find(|n| !pris(n))
        .unwrap_or(base)
}

/// Le nom d'une étiquette est-il utilisable (`{#fig:nom}`) ?
fn nom_valide(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 100
        && !n.contains(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '|' | ':'))
}

fn genre_libelle(g: Genre) -> &'static str {
    match g {
        Genre::Figure => tr("Figure"),
        Genre::Tableau => tr("Tableau"),
        Genre::Equation => tr("Équation"),
        Genre::Section => tr("Titre"),
    }
}

impl VariumApp {
    /// Les étiquettes du document, numérotées comme dans les exports.
    fn ancres(&self) -> Vec<Ancre> {
        export::prepare(&self.source, &self.effective(), &self.page).ancres
    }

    pub(super) fn ouvrir_legende(&mut self) {
        let existants = self.ancres().into_iter().map(|a| a.nom).collect();
        self.dialog = Some(super::Dialog::Legende(Legende {
            genre: 0,
            texte: String::new(),
            nom: String::new(),
            nom_auto: true,
            existants,
        }));
    }

    pub(super) fn ouvrir_renvoi(&mut self) {
        let ancres = self.ancres();
        self.dialog = Some(super::Dialog::Renvoi(Renvoi {
            choix: (!ancres.is_empty()).then_some(0),
            ancres,
            forme: 0,
            majuscule: false,
        }));
    }

    /// Le dialogue « Légende… » ; `false` pour le fermer.
    pub(super) fn legende_dialogue(&mut self, ui: &mut egui::Ui, l: &mut Legende) -> bool {
        ui.heading(tr("Insérer une légende"));
        ui.label(tr(
            "La légende est numérotée automatiquement ; un renvoi (Insertion → Renvoi…) suit son numéro.",
        ));
        ui.horizontal_wrapped(|ui| {
            for (k, (_, nom)) in GENRES.iter().enumerate() {
                ui.selectable_value(&mut l.genre, k, tr(nom));
            }
        });
        let (prefixe, nom_genre) = GENRES[l.genre.min(GENRES.len() - 1)];
        let equation = prefixe == "eq";
        let r = ui.add(
            egui::TextEdit::singleline(&mut l.texte)
                .desired_width(f32::INFINITY)
                .font(if equation {
                    egui::TextStyle::Monospace
                } else {
                    egui::TextStyle::Body
                })
                .hint_text(if equation {
                    tr("Formule LaTeX, ex. E = mc^2")
                } else {
                    tr("Texte de la légende, ex. Plan du site")
                }),
        );
        if ui.memory(|m| m.focused().is_none()) {
            r.request_focus();
        }
        if l.nom_auto {
            l.nom = nom_unique(prefixe, &nom_depuis(&l.texte), &l.existants);
        }
        ui.horizontal(|ui| {
            ui.label(tr("Étiquette"));
            ui.label(RichText::new(format!("{prefixe}:")).monospace());
            if ui
                .add(
                    egui::TextEdit::singleline(&mut l.nom)
                        .desired_width(160.0)
                        .font(egui::TextStyle::Monospace),
                )
                .changed()
            {
                l.nom_auto = false;
            }
        });
        let cle = format!("{prefixe}:{}", l.nom);
        let valide = nom_valide(&l.nom) && !l.existants.contains(&cle);
        if !valide {
            ui.label(
                RichText::new(tr(
                    "Étiquette déjà employée ou incorrecte (lettres, chiffres, tirets, sans espace)",
                ))
                .small()
                .color(err(ui)),
            );
        }
        let n = l
            .existants
            .iter()
            .filter(|e| e.starts_with(&format!("{prefixe}:")))
            .count()
            + 1;
        let apercu = if equation {
            format!("$$ {} $$   ({n})", l.texte.trim())
        } else {
            format!("{} {n} : {}", tr(nom_genre), l.texte.trim())
        };
        ui.label(RichText::new(apercu).italics().weak());
        let mut keep = true;
        ui.horizontal(|ui| {
            let ok = valide && !l.texte.trim().is_empty();
            if ui
                .add_enabled(ok, egui::Button::new(tr("Insérer")))
                .clicked()
            {
                let texte = l.texte.trim();
                let ligne = if equation {
                    format!("$$ {texte} $$ {{#{cle}}}")
                } else {
                    format!("{texte} {{#{cle}}}")
                };
                self.insert_block(&ligne);
                keep = false;
            }
            if ui.button(tr("Annuler")).clicked() {
                keep = false;
            }
        });
        keep
    }

    /// Le dialogue « Renvoi… » ; `false` pour le fermer.
    pub(super) fn renvoi_dialogue(&mut self, ui: &mut egui::Ui, r: &mut Renvoi) -> bool {
        let lang = self.page.langue;
        ui.heading(tr("Insérer un renvoi"));
        let mut keep = true;
        if r.ancres.is_empty() {
            ui.label(tr(
                "Aucune étiquette dans le document : insérez d'abord une légende (Insertion → Légende…) ou ajoutez {#sec:nom} à la fin d'un titre.",
            ));
            keep = !ui.button(tr("Fermer")).clicked();
            return keep;
        }
        ui.label(tr("Renvoyer à :"));
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                for (k, a) in r.ancres.iter().enumerate() {
                    let num = if a.numero.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", a.numero)
                    };
                    let titre = if a.titre.chars().count() > 50 {
                        format!("{}…", a.titre.chars().take(50).collect::<String>())
                    } else {
                        a.titre.clone()
                    };
                    let texte = format!("{}{num} — {titre}", genre_libelle(a.genre));
                    if ui
                        .selectable_label(r.choix == Some(k), texte)
                        .on_hover_text(&a.nom)
                        .clicked()
                    {
                        r.choix = Some(k);
                    }
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Écrire"));
            ui.radio_value(&mut r.forme, 0, tr("le numéro (« figure 3 »)"));
            ui.radio_value(&mut r.forme, 1, tr("la page"));
            ui.radio_value(&mut r.forme, 2, tr("le titre"));
            ui.radio_value(&mut r.forme, 3, tr("le numéro seul"));
        });
        ui.add_enabled_ui(r.forme == 0, |ui| {
            ui.checkbox(&mut r.majuscule, tr("Majuscule (début de phrase)"));
        });
        let choisie = r.choix.and_then(|k| r.ancres.get(k));
        if let Some(a) = choisie {
            let apercu = match r.forme {
                0 => {
                    let t = a.texte(lang);
                    if r.majuscule {
                        let mut c = t.chars();
                        c.next()
                            .map(|p| p.to_uppercase().chain(c).collect())
                            .unwrap_or_default()
                    } else {
                        t
                    }
                }
                1 => format!("{} …", varium_core::renvois::mot_page(lang)),
                2 => a.titre.clone(),
                _ => a.numero.clone(),
            };
            ui.label(
                RichText::new(trf!("Aperçu : {apercu}", apercu))
                    .italics()
                    .weak(),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(choisie.is_some(), egui::Button::new(tr("Insérer")))
                .clicked()
                && let Some(a) = choisie
            {
                let mut nom = a.nom.clone();
                if r.forme == 0 && r.majuscule {
                    let mut c = nom.chars();
                    nom = c
                        .next()
                        .map(|p| p.to_uppercase().chain(c).collect())
                        .unwrap_or_default();
                }
                let forme = match r.forme {
                    1 => "|page",
                    2 => "|titre",
                    3 => "|num",
                    _ => "",
                };
                let texte = format!("{{@{nom}{forme}}}");
                self.insert(&texte, None);
                keep = false;
            }
            if ui.button(tr("Annuler")).clicked() {
                keep = false;
            }
        });
        keep
    }
}

// Les tests restent à la fin du fichier (clippy : items_after_test_module).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_d_etiquettes() {
        assert_eq!(nom_depuis("Plan du site"), "plan-du-site");
        assert_eq!(
            nom_depuis("Évolution des ventes (2026)"),
            "evolution-des-ventes-2026"
        );
        assert_eq!(nom_depuis("  "), "");
        let ex = vec!["fig:plan".to_string(), "fig:1".to_string()];
        assert_eq!(nom_unique("fig", "plan", &ex), "plan-2");
        assert_eq!(nom_unique("tab", "plan", &ex), "plan");
        assert_eq!(nom_unique("fig", "", &ex), "3");
        assert!(nom_valide("plan-du-site"));
        assert!(!nom_valide("plan du site"));
        assert!(!nom_valide(""));
    }
}
