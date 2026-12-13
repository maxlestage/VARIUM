//! La partie d'`arboard` dont se sert Varium (collage intelligent de Documents),
//! sur UIPasteboard : `use crate::ios::arboard;` remplace la crate sur iPadOS.

use super::presse_papiers;

/// Presse-papiers vide ou sans le format demandé.
#[derive(Debug)]
pub struct Error;

/// Le presse-papiers général de l'iPad.
pub struct Clipboard;

/// Lecture d'un format particulier.
pub struct Get;

impl Clipboard {
    pub fn new() -> Result<Self, Error> {
        Ok(Self)
    }

    pub fn get(&mut self) -> Get {
        Get
    }

    pub fn get_text(&mut self) -> Result<String, Error> {
        presse_papiers::lire_texte().ok_or(Error)
    }
}

impl Get {
    /// Le HTML du collage en cours (`public.html`).
    pub fn html(self) -> Result<String, Error> {
        presse_papiers::html_du_collage().ok_or(Error)
    }
}
