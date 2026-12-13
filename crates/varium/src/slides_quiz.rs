//! Présentation : diapositives de quiz et de résultats (éditeur dans
//! l'inspecteur, révélation et minuteur pendant le diaporama) et export en GIF
//! animé (réglages, progression, annulation, tâche de fond).
//!
//! Sous-module de `slides_ui` : il prolonge `SlidesApp`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Color32, RichText, Vec2};
use varium_slides::{
    AnimationError, Deck, GifOptions, Layout, MAX_ANSWERS, MIN_ANSWERS, Object, Quiz, ResultItem,
    Results, ResultsKind, Slide,
};

use super::{SlidesApp, rgb};
use crate::tr::tr;

// ---------------------------------------------------------------- Diaporama

/// L'état d'un quiz pendant le diaporama.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct QuizShow {
    /// La bonne réponse est montrée (clic, appui ou touche R).
    pub revealed: bool,
    /// Secondes restantes du minuteur (`None` : pas de minuteur).
    pub remaining: Option<u32>,
}

/// Les objets dessinés sous ceux de la diapositive `i` : réponses du quiz,
/// minuteur ou barres des résultats ([`Slide::generated_objects`]), avec l'état
/// du diaporama (révélation, temps restant) s'il y en a un.
pub(super) fn objets_generes(deck: &Deck, i: usize, show: Option<QuizShow>) -> Vec<Object> {
    let Some(s) = deck.slides.get(i) else {
        return Vec::new();
    };
    if s.quiz.is_none() && s.results.is_none() {
        return Vec::new();
    }
    let pal = deck.slide_palette(i);
    match (&s.quiz, show) {
        (Some(q), Some(show)) => {
            let mut q = q.normalized();
            q.reveal |= show.revealed;
            let temp = Slide {
                quiz: Some(q.clone()),
                ..Slide::new(Layout::TitleOnly)
            };
            let mut objets = temp.generated_objects(&pal, deck.aspect);
            // Le minuteur (dernier objet) compte à rebours.
            if q.timer > 0
                && let (Some(r), Some(o)) = (show.remaining, objets.last_mut())
            {
                o.text = format!("**{r} s**");
            }
            objets
        }
        _ => s.generated_objects(&pal, deck.aspect),
    }
}

/// Le quiz de la diapositive a-t-il une réponse à révéler ?
pub(super) fn a_reveler(s: &Slide) -> bool {
    s.quiz
        .as_ref()
        .is_some_and(|q| q.correct.is_some() && !q.reveal)
}

impl SlidesApp {
    /// L'état du quiz de la diapositive montrée (révélation, temps restant) ;
    /// demande une nouvelle image tant que le minuteur tourne.
    pub(super) fn etat_quiz(&self, ctx: &egui::Context) -> Option<QuizShow> {
        let (i, since) = self.presenting?;
        let q = self.deck.slides.get(i)?.quiz.as_ref()?;
        let now = ctx.input(|inp| inp.time);
        let remaining = (q.timer > 0).then(|| {
            let ecoule = (now - since).max(0.0) as u32;
            q.timer.saturating_sub(ecoule)
        });
        if remaining.is_some_and(|r| r > 0) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        Some(QuizShow {
            revealed: self.quiz_revele == Some(i),
            remaining,
        })
    }

    // ------------------------------------------------------------ Insertion

    /// Nouvelle diapositive de quiz après la diapositive courante.
    pub(super) fn inserer_quiz(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.snapshot(now, false);
        let at = self.deck.add_slide(self.current, Layout::TitleOnly);
        let transition = self.deck.slides[at].transition;
        self.deck.slides[at] = Slide {
            transition,
            ..Slide::new_quiz(
                tr("Votre question ?"),
                Quiz::new(
                    [String::new(), String::new(), String::new(), String::new()],
                    None,
                ),
            )
        };
        self.current = at;
        self.selected = None;
        self.inspecteur = true;
    }

    /// Nouvelle diapositive de résultats ; après un quiz, une barre par réponse.
    pub(super) fn inserer_resultats(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.snapshot(now, false);
        let (titre, resultats) = match self.deck.slides.get(self.current) {
            Some(s) if s.quiz.is_some() => (
                s.title.clone(),
                Results::from_quiz(s.quiz.as_ref().unwrap_or(&Quiz::default()), &[]),
            ),
            _ => (
                tr("Résultats").to_string(),
                Results::from_counts(
                    ResultsKind::Bars,
                    [(tr("Oui"), 0.0), (tr("Non"), 0.0), (tr("Sans avis"), 0.0)],
                ),
            ),
        };
        let at = self.deck.add_slide(self.current, Layout::TitleOnly);
        let transition = self.deck.slides[at].transition;
        self.deck.slides[at] = Slide {
            transition,
            ..Slide::new_results(&titre, resultats)
        };
        self.current = at;
        self.selected = None;
        self.inspecteur = true;
    }

    // ------------------------------------------------------------ Inspecteur

    /// L'éditeur du quiz ou des résultats de la diapositive `i` (inspecteur).
    pub(super) fn quiz_inspector(&mut self, ui: &mut egui::Ui, i: usize, now: f64) {
        let Some(s) = self.deck.slides.get(i) else {
            return;
        };
        if let Some(q) = s.quiz.clone() {
            let mut q2 = q.clone();
            let mut resultats = false;
            ui.separator();
            ui.label(RichText::new(tr("Quiz")).strong());
            ui.label(
                RichText::new(tr("La question est le titre de la diapositive."))
                    .small()
                    .weak(),
            );
            let mut retirer = None;
            for k in 0..q2.answers.len() {
                ui.horizontal(|ui| {
                    let c = varium_slides::ANSWER_COLORS[k % varium_slides::ANSWER_COLORS.len()];
                    ui.label(
                        RichText::new(Quiz::letter(k).to_string())
                            .strong()
                            .color(Color32::WHITE)
                            .background_color(rgb(c)),
                    );
                    let bonne = q2.correct == Some(k);
                    if ui
                        .selectable_label(bonne, "✔")
                        .on_hover_text(tr("Bonne réponse"))
                        .clicked()
                    {
                        q2.correct = if bonne { None } else { Some(k) };
                    }
                    let largeur = (ui.available_width() - 40.0).max(80.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut q2.answers[k])
                            .desired_width(largeur)
                            .hint_text(tr("Réponse")),
                    );
                    if q2.answers.len() > MIN_ANSWERS
                        && ui
                            .button("✕")
                            .on_hover_text(tr("Retirer la réponse"))
                            .clicked()
                    {
                        retirer = Some(k);
                    }
                });
            }
            if let Some(k) = retirer {
                q2.answers.remove(k);
                q2.correct = match q2.correct {
                    Some(c) if c == k => None,
                    Some(c) if c > k => Some(c - 1),
                    c => c,
                };
            }
            if q2.answers.len() < MAX_ANSWERS && ui.button(tr("+ Ajouter une réponse")).clicked() {
                q2.answers.push(String::new());
            }
            if q2.correct.is_none() {
                ui.label(
                    RichText::new(tr("Sans bonne réponse : c'est un sondage."))
                        .small()
                        .weak(),
                );
            }
            ui.horizontal(|ui| {
                ui.label(tr("Minuteur"));
                ui.add(
                    egui::DragValue::new(&mut q2.timer)
                        .range(0..=3600)
                        .speed(1.0)
                        .custom_formatter(|v, _| secondes(v))
                        .custom_parser(|t| t.replace(',', ".").parse().ok())
                        .suffix(" s"),
                );
                if q2.timer == 0 {
                    ui.label(RichText::new(tr("(aucun)")).weak());
                }
            });
            ui.checkbox(
                &mut q2.reveal,
                tr("Montrer la bonne réponse dans les exports"),
            )
            .on_hover_text(tr(
                "Pendant le diaporama, un clic, un appui ou la touche R révèle la bonne réponse",
            ));
            if ui
                .button(tr("Diapositive de résultats"))
                .on_hover_text(tr("Une barre par réponse, à remplir avec les votes"))
                .clicked()
            {
                resultats = true;
            }
            let q2 = q2.normalized();
            if q2 != q {
                self.snapshot(now, true);
                self.deck.slides[i].quiz = Some(q2);
            }
            if resultats {
                let ctx = ui.ctx().clone();
                self.inserer_resultats(&ctx);
            }
            return;
        }
        let Some(r) = s.results.clone() else {
            return;
        };
        let mut r2 = r.clone();
        ui.separator();
        ui.label(RichText::new(tr("Résultats")).strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut r2.kind, ResultsKind::Bars, tr("Barres"));
            ui.selectable_value(&mut r2.kind, ResultsKind::WordCloud, tr("Nuage de mots"));
        });
        let mut retirer = None;
        // Libellé, nombre et ✕ sur une ligne, à la largeur de l'inspecteur.
        let largeur = (ui.available_width() - 130.0).max(80.0);
        for (k, it) in r2.items.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut it.label)
                        .desired_width(largeur)
                        .hint_text(tr("Libellé")),
                );
                ui.add(
                    egui::DragValue::new(&mut it.count)
                        .range(0.0..=1e9)
                        .speed(1.0)
                        .max_decimals(1),
                );
                if ui.button("✕").clicked() {
                    retirer = Some(k);
                }
            });
        }
        if let Some(k) = retirer {
            r2.items.remove(k);
            r2.highlight = match r2.highlight {
                Some(h) if h == k => None,
                Some(h) if h > k => Some(h - 1),
                h => h,
            };
        }
        if r2.items.len() < varium_slides::MAX_RESULT_ITEMS
            && ui.button(tr("+ Ajouter un élément")).clicked()
        {
            r2.items.push(ResultItem::default());
        }
        if r2.kind == ResultsKind::Bars && !r2.items.is_empty() {
            let nom = |h: Option<usize>| match h.and_then(|h| r2.items.get(h)) {
                Some(it) if !it.label.trim().is_empty() => it.label.clone(),
                Some(_) => trf!("élément {n}", n = h.unwrap_or(0) + 1),
                None => tr("aucun").to_string(),
            };
            let mut h = r2.highlight;
            egui::ComboBox::from_label(tr("Mis en valeur"))
                .selected_text(nom(h))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut h, None, tr("aucun"));
                    for k in 0..r2.items.len() {
                        ui.selectable_value(&mut h, Some(k), nom(Some(k)));
                    }
                });
            r2.highlight = h;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                "Ou collez les réponses reçues (une par ligne), puis comptez :",
            ))
            .small(),
        );
        ui.add(
            egui::TextEdit::multiline(&mut self.resultats_texte)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        let texte = self.resultats_texte.trim().to_string();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !texte.is_empty(),
                    egui::Button::new(tr("Compter les lignes")),
                )
                .clicked()
            {
                let kind = r2.kind;
                r2 = Results::from_lines(kind, &texte);
            }
            if ui
                .add_enabled(!texte.is_empty(), egui::Button::new(tr("Nuage de mots")))
                .on_hover_text(tr("Compte les mots du texte (sans les mots courants)"))
                .clicked()
            {
                r2 = Results::from_words(&texte);
            }
        });
        if r2 != r {
            self.snapshot(now, true);
            self.deck.slides[i].results = Some(r2);
        }
    }

    // ------------------------------------------------------------ GIF animé

    pub(super) fn ouvrir_gif(&mut self) {
        if self.gif.is_none() {
            self.gif = Some(GifDialog {
                options: GifOptions {
                    animation: varium_slides::AnimationOptions {
                        use_rehearsed: self.deck.total_duration().is_some(),
                        ..Default::default()
                    },
                    ..GifOptions::default()
                },
                tache: None,
            });
        }
    }

    pub(super) fn gif_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.gif.take() else {
            return;
        };
        let lang = crate::tr::lang();
        // Export terminé ?
        let fini = d
            .tache
            .as_ref()
            .and_then(|t| t.resultat.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(res) = fini {
            d.tache = None;
            match res {
                Ok(octets) => {
                    let taille = octets.len();
                    self.io.save(
                        ctx,
                        format!("{}.gif", self.stem()),
                        "image/gif",
                        octets,
                        false,
                    );
                    self.notify(
                        ctx,
                        trf!("GIF animé prêt ({ko} Ko)", ko = taille.div_ceil(1024)),
                        false,
                    );
                    return;
                }
                Err(AnimationError::Cancelled) => {}
                Err(e) => self.notify(ctx, e.message_in(lang), true),
            }
        }
        let mut open = true;
        let mut lancer = false;
        let mut annuler = false;
        let minutage = self.deck.total_duration().is_some();
        let duree = self.deck.animation_duration(&d.options.animation);
        crate::tactile::fenetre_haute(egui::Window::new(tr("GIF animé")), ctx, 780.0)
            .id(egui::Id::unique("slides-gif"))
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Le diaporama en une image animée, avec ses transitions : pour un message, un site ou un réseau social.",
                ));
                ui.add_space(4.0);
                let o = &mut d.options;
                ui.add_enabled_ui(d.tache.is_none(), |ui| {
                    egui::Grid::new("slides-gif-grille")
                        .num_columns(2)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(tr("Hauteur"));
                            ui.horizontal(|ui| {
                                for h in [240, 360, 480, 720] {
                                    ui.selectable_value(&mut o.animation.height, h, format!("{h}"));
                                }
                                ui.label(RichText::new("px").weak());
                            });
                            ui.end_row();
                            ui.label(tr("Durée d'une diapositive"));
                            ui.add_enabled(
                                !(o.animation.use_rehearsed && minutage),
                                egui::DragValue::new(&mut o.animation.slide_secs)
                                    .range(0.5..=60.0)
                                    .speed(0.1)
                                    .custom_formatter(|v, _| secondes(v))
                                    .custom_parser(|t| t.replace(',', ".").parse().ok())
                                    .suffix(" s"),
                            );
                            ui.end_row();
                            ui.label("");
                            ui.add_enabled(
                                minutage,
                                egui::Checkbox::new(
                                    &mut o.animation.use_rehearsed,
                                    tr("Utiliser le minutage répété"),
                                ),
                            );
                            ui.end_row();
                            ui.label(tr("Transitions"));
                            ui.add(
                                egui::DragValue::new(&mut o.animation.transition_secs)
                                    .range(0.0..=3.0)
                                    .speed(0.05)
                                    .custom_formatter(|v, _| secondes(v))
                                    .custom_parser(|t| t.replace(',', ".").parse().ok())
                                    .suffix(" s"),
                            );
                            ui.end_row();
                            ui.label(tr("Images par seconde"));
                            ui.add(egui::DragValue::new(&mut o.animation.fps).range(2..=30));
                            ui.end_row();
                            ui.label(tr("Couleurs"));
                            ui.horizontal_wrapped(|ui| {
                                for c in [64u16, 128, 256] {
                                    ui.selectable_value(&mut o.colors, c, c.to_string());
                                }
                            });
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut o.dither, tr("Tramage (dégradés plus doux)"));
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut o.loop_forever, tr("Rejouer en boucle"));
                            ui.end_row();
                        });
                });
                ui.label(
                    RichText::new(trf!(
                        "Durée de l'animation : {t}",
                        t = varium_slides::format_duration(duree)
                    ))
                    .small()
                    .weak(),
                );
                ui.separator();
                match &d.tache {
                    Some(t) => {
                        let p = *t.progression.lock().unwrap_or_else(|e| e.into_inner());
                        ui.add(
                            egui::ProgressBar::new(p.clamp(0.0, 1.0))
                                .show_percentage()
                                .desired_width(ui.available_width().min(360.0)),
                        );
                        annuler = ui
                            .add(egui::Button::new(tr("Annuler")).min_size(Vec2::new(90.0, 0.0)))
                            .clicked();
                    }
                    None => lancer = ui.button(tr("Créer le GIF…")).clicked(),
                }
            });
        if annuler && let Some(t) = &d.tache {
            t.annule.store(true, Ordering::Relaxed);
        }
        if lancer {
            d.tache = Some(self.lancer_gif(ctx, d.options));
        }
        if d.tache.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !open && let Some(t) = &d.tache {
            // Fermer pendant l'export l'annule.
            t.annule.store(true, Ordering::Relaxed);
        }
        if open {
            self.gif = Some(d);
        }
    }

    /// Lance l'export dans une tâche de fond, avec les polices de l'export PNG.
    fn lancer_gif(&mut self, ctx: &egui::Context, options: GifOptions) -> Arc<TacheGif> {
        let polices = super::polices_raster(ctx);
        let mut deck = self.deck.clone();
        deck.prune_media();
        let tache = Arc::new(TacheGif::default());
        let t = tache.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let fonts = super::raster_fonts(&polices);
            let res = deck.to_gif(&fonts, &options, &mut |f| {
                *t.progression.lock().unwrap_or_else(|e| e.into_inner()) = f;
                ctx.request_repaint();
                !t.annule.load(Ordering::Relaxed)
            });
            *t.resultat.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
            ctx.request_repaint();
        });
        tache
    }
}

/// Une durée à la française : `0,6`, `3`.
fn secondes(v: f64) -> String {
    let t = format!("{:.2}", v);
    let t = t.trim_end_matches('0').trim_end_matches('.');
    t.replace('.', ",")
}

/// Fenêtre « GIF animé ».
pub(super) struct GifDialog {
    options: GifOptions,
    tache: Option<Arc<TacheGif>>,
}

/// L'export en cours : progression, annulation et résultat.
#[derive(Default)]
pub(super) struct TacheGif {
    progression: Mutex<f32>,
    annule: AtomicBool,
    resultat: Mutex<Option<Result<Vec<u8>, AnimationError>>>,
}

// Les tests restent à la fin du fichier (clippy : items_after_test_module).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiz_revele_et_minuteur_pendant_le_diaporama() {
        let mut deck = Deck::new();
        let mut q = Quiz::new(["Paris", "Lyon", "Nice"], Some(0));
        q.timer = 30;
        deck.slides = vec![Slide::new_quiz("Capitale ?", q)];
        assert!(a_reveler(&deck.slides[0]));
        let fige = objets_generes(&deck, 0, None);
        // Trois réponses et le minuteur.
        assert_eq!(fige.len(), 4);
        assert_eq!(fige[3].text, "**30 s**");
        let show = QuizShow {
            revealed: true,
            remaining: Some(12),
        };
        let vivant = objets_generes(&deck, 0, Some(show));
        assert_eq!(vivant[3].text, "**12 s**");
        // La bonne réponse est entourée, les autres pâlissent.
        assert!(vivant[0].stroke.is_some() && fige[0].stroke.is_none());
        assert_ne!(vivant[1].fill, fige[1].fill);
        // Une diapositive ordinaire n'a rien de plus.
        deck.slides.push(Slide::new(Layout::TitleContent));
        assert!(objets_generes(&deck, 1, None).is_empty());
        assert!(!a_reveler(&deck.slides[1]));
        assert_eq!(secondes(0.6), "0,6");
        assert_eq!(secondes(3.0), "3");
    }
}
