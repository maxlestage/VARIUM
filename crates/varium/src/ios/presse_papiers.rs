//! Presse-papiers de l'iPad (UIPasteboard).
//!
//! Sans la fonction `clipboard` d'eframe (arboard ne connaît pas iOS), egui-winit
//! garde le texte copié pour lui seul : on le recopie ici dans UIPasteboard, et le
//! collage (⌘V, menu Édition, `paste:`) lit UIPasteboard. Le HTML (`public.html`)
//! est lu au même moment, pour le collage intelligent de Documents : lire le
//! presse-papiers hors d'une action de collage fait demander l'autorisation par
//! iPadOS (« Autoriser le collage ? »).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use objc2_foundation::NSString;
use objc2_ui_kit::UIPasteboard;

/// Le HTML lu au dernier collage, et quand.
static HTML: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Le texte du presse-papiers.
pub fn lire_texte() -> Option<String> {
    // SAFETY : UIPasteboard est utilisable depuis n'importe quel fil.
    let s = unsafe { UIPasteboard::generalPasteboard().string() }?;
    Some(s.to_string())
}

/// Le HTML du presse-papiers (`public.html`).
fn lire_html() -> Option<String> {
    let pb = UIPasteboard::generalPasteboard();
    let data = pb.dataForPasteboardType(&NSString::from_str("public.html"))?;
    String::from_utf8(data.to_vec()).ok()
}

/// Met du texte dans le presse-papiers.
pub fn ecrire_texte(texte: &str) {
    // SAFETY : chaîne valide ; UIPasteboard est utilisable depuis n'importe quel fil.
    unsafe { UIPasteboard::generalPasteboard().setString(Some(&NSString::from_str(texte))) };
}

/// Au moment d'un collage : le texte (fins de ligne Unix), et le HTML mis de côté
/// pour [`html_du_collage`].
pub fn pour_coller() -> Option<String> {
    let html = lire_html();
    *HTML.lock().unwrap_or_else(|e| e.into_inner()) = html.map(|h| (h, Instant::now()));
    lire_texte()
        .map(|t| t.replace("\r\n", "\n"))
        .filter(|t| !t.is_empty())
}

/// Le HTML du collage en cours (lu par [`pour_coller`] il y a moins de 5 s).
pub fn html_du_collage() -> Option<String> {
    let recent = HTML
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(_, t)| t.elapsed() < Duration::from_secs(5))
        .map(|(h, _)| h.clone());
    recent.or_else(lire_html)
}

/// Après chaque image : le texte copié ou coupé par egui part dans UIPasteboard.
pub fn apres_image(ctx: &egui::Context) {
    let copies: Vec<String> = ctx.output(|o| {
        o.commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(t) if !t.is_empty() => Some(t.clone()),
                _ => None,
            })
            .collect()
    });
    if let Some(t) = copies.last() {
        ecrire_texte(t);
    }
}

/// Avant chaque image : un collage demandé par l'interface
/// (`ViewportCommand::RequestPaste`) reçoit d'egui-winit son presse-papiers
/// interne ; on le remplace par celui de l'iPad.
pub fn corriger_collages(raw: &mut egui::RawInput) {
    if !raw
        .events
        .iter()
        .any(|e| matches!(e, egui::Event::Paste(_)))
    {
        return;
    }
    let texte = pour_coller();
    raw.events.retain_mut(|e| match e {
        egui::Event::Paste(t) => match &texte {
            Some(nouveau) => {
                t.clone_from(nouveau);
                true
            }
            None => false,
        },
        _ => true,
    });
}
