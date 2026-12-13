//! La partie de `rfd` (dialogues de fichiers) dont se sert Varium, sur le
//! sélecteur de documents d'iPadOS : `use crate::ios::rfd;` remplace la crate,
//! et les modules gardent le même code que sur le bureau.
//!
//! Comme avec rfd, les dialogues sont attendus depuis un fil secondaire ; le
//! sélecteur, lui, est présenté sur le fil principal.

use std::path::{Path, PathBuf};

use super::fichiers::{self, Choix};

/// Un dialogue « Ouvrir » (fichiers ou dossier).
#[derive(Default)]
pub struct AsyncFileDialog {
    extensions: Vec<String>,
}

impl AsyncFileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sans effet : le sélecteur d'iPadOS n'a pas de titre.
    pub fn set_title(self, _titre: impl Into<String>) -> Self {
        self
    }

    /// Les extensions s'ajoutent aux types proposés par le sélecteur.
    pub fn add_filter(mut self, _nom: impl Into<String>, extensions: &[impl ToString]) -> Self {
        self.extensions
            .extend(extensions.iter().map(|e| e.to_string().to_lowercase()));
        self
    }

    fn choix(self, plusieurs: bool) -> Choix {
        Choix::Fichiers {
            extensions: self.extensions,
            plusieurs,
        }
    }

    pub async fn pick_file(self) -> Option<FileHandle> {
        fichiers::choisir(self.choix(false))
            .into_iter()
            .next()
            .map(FileHandle)
    }

    pub async fn pick_files(self) -> Option<Vec<FileHandle>> {
        let v: Vec<FileHandle> = fichiers::choisir(self.choix(true))
            .into_iter()
            .map(FileHandle)
            .collect();
        (!v.is_empty()).then_some(v)
    }

    pub async fn pick_folder(self) -> Option<FileHandle> {
        fichiers::choisir(Choix::Dossier)
            .into_iter()
            .next()
            .map(FileHandle)
    }
}

/// Un fichier (ou dossier) choisi, accessible pour toute la session.
pub struct FileHandle(PathBuf);

impl FileHandle {
    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn file_name(&self) -> String {
        self.0
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub async fn read(&self) -> Vec<u8> {
        std::fs::read(&self.0).unwrap_or_default()
    }
}
