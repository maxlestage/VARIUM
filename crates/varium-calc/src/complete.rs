//! « Le tableau qui se complète » : quand on tape dans une liste à intitulés
//! (« Date | Libellé | Quantité | Montant »), Varium propose d'un clic ce qui
//! manque encore pour en faire un vrai tableau :
//! - la **ligne de total** juste dessous : somme des colonnes monétaires et
//!   des quantités, moyenne des pourcentages (une remise moyenne), avec le mot
//!   « Total » dans la première colonne, en gras et au format de la colonne ;
//! - l'**en-tête figé** quand la liste dépasse l'écran, pour garder les
//!   intitulés sous les yeux en faisant défiler.
//!
//! Règles prudentes :
//! - l'intitulé est un texte au-dessus d'une colonne sans trou jusqu'à la
//!   cellule tapée, la liste a au moins trois lignes et la colonne au moins
//!   deux nombres, sans aucun texte ;
//! - on ne fait pas la somme de ce qui ne s'additionne pas : dates, années,
//!   numéros, codes (intitulé inconnu), prix unitaires à côté d'une quantité,
//!   taux de TVA ;
//! - rien n'est proposé si la liste a déjà son total (formule `SOMME`, `SUM`,
//!   `MOYENNE`… sous une colonne de valeurs, ou ligne intitulée « Total »,
//!   juste à la fin ou après une ligne vide) ;
//! - un volet déjà figé n'est jamais changé, et l'en-tête n'est figé que s'il
//!   est près du haut de la feuille.

use crate::eval::is_formula;
use crate::format::NumberFormat;
use crate::presente::{MOTS_PRIX, MOTS_TAXE, MOTS_TOTAL, Nature, contient, mots, nature};
use crate::refs::{CellRef, MAX_COLS, MAX_ROWS, col_name};
use crate::value::Value;
use crate::workbook::Workbook;

/// Longueur maximale d'une liste examinée.
const MAX_LIGNES: u32 = 10_000;

/// Largeur maximale de l'en-tête d'un tableau examiné.
const MAX_LARGEUR: u32 = 64;

/// Lignes de données nécessaires avant de proposer un total.
pub const LIGNES_MIN_TOTAL: u32 = 3;

/// L'en-tête n'est figé que s'il se trouve dans les premières lignes.
const ENTETE_MAX_FIGEE: u32 = 5;

/// Mots d'une ligne de total déjà là (« Total », « Sous-total », « Somme »…).
pub(crate) const MOTS_LIGNE_TOTAL: &[&str] = &[
    "total",
    "totaux",
    "subtotal",
    "somme",
    "sum",
    "totals",
    "summe",
    "gesamt",
    "gesamtsumme",
    "totale",
    "totali",
    "suma",
    "soma",
    "totales",
    "totais",
];

/// Fonctions d'une formule de total déjà là.
const FONCTIONS_TOTAL: &[&str] = &[
    "SOMME(",
    "SUM(",
    "MOYENNE(",
    "AVERAGE(",
    "SOUS.TOTAL(",
    "SUBTOTAL(",
    "AGGREGAT(",
    "AGGREGATE(",
];

/// Calcul de la ligne de total pour une colonne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TotalColonne {
    /// Montants, quantités : `=SOMME(B2:B11)`.
    Somme,
    /// Pourcentages : `=MOYENNE(D2:D11)`.
    Moyenne,
}

/// Ce que Varium propose pour compléter le tableau.
#[derive(Clone, Debug, PartialEq)]
pub struct TableauComplete {
    pub sheet: usize,
    /// Ligne des intitulés.
    pub entete: u32,
    /// Colonnes du tableau (intitulés contigus).
    pub gauche: u32,
    pub droite: u32,
    /// Dernière ligne de la liste.
    pub fin: u32,
    /// Colonnes de la ligne de total (vide : la liste a déjà son total).
    pub totaux: Vec<(u32, TotalColonne)>,
    /// Colonne où écrire « Total ».
    pub etiquette: Option<u32>,
    /// Figer les lignes jusqu'à l'en-tête compris.
    pub figer: bool,
}

impl TableauComplete {
    /// Ligne qui recevra le total.
    pub fn ligne_total(&self) -> u32 {
        self.fin + 1
    }

    /// Formule de la colonne `col` dans la ligne de total.
    pub fn formule(&self, col: u32, total: TotalColonne) -> String {
        let f = match total {
            TotalColonne::Somme => "SOMME",
            TotalColonne::Moyenne => "MOYENNE",
        };
        let c = col_name(col);
        format!("={f}({c}{}:{c}{})", self.entete + 2, self.fin + 1)
    }

    /// Première formule de la ligne de total, pour l'annoncer.
    pub fn premiere_formule(&self) -> Option<(CellRef, String)> {
        self.totaux
            .first()
            .map(|&(c, t)| (CellRef::new(self.ligne_total(), c), self.formule(c, t)))
    }

    /// Nombre de sommes et de moyennes.
    pub fn sommes_et_moyennes(&self) -> (usize, usize) {
        let s = self
            .totaux
            .iter()
            .filter(|(_, t)| *t == TotalColonne::Somme)
            .count();
        (s, self.totaux.len() - s)
    }
}

impl Workbook {
    /// Que proposer pour le tableau où l'on vient de taper `at` ?
    /// `lignes_visibles` : hauteur de l'écran en lignes (pour l'en-tête figé).
    /// `None` si `at` n'est pas dans une liste à intitulés ou s'il n'y a rien
    /// d'utile à proposer.
    pub fn tableau_qui_se_complete(
        &self,
        sheet: usize,
        at: CellRef,
        lignes_visibles: u32,
    ) -> Option<TableauComplete> {
        let sh = self.sheets.get(sheet)?;
        if at.row >= MAX_ROWS || at.col >= MAX_COLS {
            return None;
        }
        let vide = |r: u32, c: u32| self.input(sheet, CellRef::new(r, c)).trim().is_empty();
        if vide(at.row, at.col) {
            return None;
        }
        // L'intitulé : en remontant la colonne sans trou.
        let mut entete = at.row;
        while entete > 0 && at.row - entete < MAX_LIGNES && !vide(entete - 1, at.col) {
            entete -= 1;
        }
        let texte = |col: u32| -> bool {
            matches!(self.value(sheet, CellRef::new(entete, col)),
                Value::Text(t) if !t.trim().is_empty())
        };
        if !texte(at.col) || is_formula(self.input(sheet, CellRef::new(entete, at.col))) {
            return None;
        }
        // Colonnes du tableau : intitulés contigus de part et d'autre.
        let mut gauche = at.col;
        while gauche > 0 && at.col - gauche < MAX_LARGEUR && texte(gauche - 1) {
            gauche -= 1;
        }
        let mut droite = at.col;
        while droite + 1 < MAX_COLS && droite - at.col < MAX_LARGEUR && texte(droite + 1) {
            droite += 1;
        }
        // Fin de la liste : dernière ligne avant une ligne entièrement vide.
        let mut fin = entete;
        while fin - entete < MAX_LIGNES
            && fin + 1 < MAX_ROWS
            && !(gauche..=droite).all(|c| vide(fin + 1, c))
        {
            fin += 1;
        }
        if fin + 1 >= MAX_ROWS {
            return None;
        }

        // La ligne de total, si la liste n'a pas déjà la sienne.
        let deja_total = self.est_ligne_de_total(sheet, fin, gauche, droite, entete)
            || (fin + 2 < MAX_ROWS
                && self.est_ligne_de_total(sheet, fin + 2, gauche, droite, entete));
        let mut totaux = Vec::new();
        if !deja_total && fin - entete >= LIGNES_MIN_TOTAL {
            let intitules: Vec<Vec<String>> = (gauche..=droite)
                .map(|c| mots(self.input(sheet, CellRef::new(entete, c))))
                .collect();
            let avec_quantite = intitules.iter().any(|m| nature(m) == Some(Nature::Entier));
            for c in gauche..=droite {
                let m = &intitules[(c - gauche) as usize];
                if let Some(t) = self.total_de_colonne(sheet, c, entete, fin, m, avec_quantite) {
                    totaux.push((c, t));
                }
            }
        }
        // L'en-tête figé, quand la liste (et son total) dépasse l'écran.
        let figer = sh.frozen_rows == 0
            && sh.frozen_cols == 0
            && entete < ENTETE_MAX_FIGEE
            && lignes_visibles > 0
            && fin + 2 > lignes_visibles
            && (!totaux.is_empty() || deja_total);
        if totaux.is_empty() && !figer {
            return None;
        }
        let etiquette = (!totaux.is_empty()
            && !totaux.iter().any(|&(c, _)| c == gauche)
            && vide(fin + 1, gauche))
        .then_some(gauche);
        Some(TableauComplete {
            sheet,
            entete,
            gauche,
            droite,
            fin,
            totaux,
            etiquette,
            figer,
        })
    }

    /// La ligne `r` est-elle déjà une ligne de total ? Un intitulé « Total »,
    /// ou une formule `SOMME(…)` sur une plage de plusieurs lignes de la liste
    /// (un total de ligne, `=SOMME(B5:D5)`, n'en est pas un).
    pub(crate) fn est_ligne_de_total(
        &self,
        sheet: usize,
        r: u32,
        gauche: u32,
        droite: u32,
        entete: u32,
    ) -> bool {
        (gauche..=droite).any(|c| {
            let at = CellRef::new(r, c);
            let input = self.input(sheet, at);
            if is_formula(input) {
                let f = input.to_uppercase();
                FONCTIONS_TOTAL.iter().any(|n| f.contains(n)) && plage_verticale(&f, entete)
            } else {
                matches!(self.value(sheet, at), Value::Text(t)
                    if contient(&mots(&t), MOTS_LIGNE_TOTAL) || t.to_lowercase().starts_with("sous-total"))
            }
        })
    }

    /// Le total qui convient à la colonne `c`, s'il y en a un.
    fn total_de_colonne(
        &self,
        sheet: usize,
        c: u32,
        entete: u32,
        fin: u32,
        m: &[String],
        avec_quantite: bool,
    ) -> Option<TotalColonne> {
        let mut nombres = Vec::new();
        let mut format = NumberFormat::General;
        for r in entete + 1..=fin {
            let at = CellRef::new(r, c);
            match self.value(sheet, at) {
                Value::Number(n) => nombres.push(n),
                Value::Empty => {}
                Value::Text(t) if t.trim().is_empty() => {}
                // Un texte ou une erreur : ce n'est pas une colonne de valeurs.
                _ => return None,
            }
            let f = self.format(sheet, at).number;
            if format == NumberFormat::General && f != NumberFormat::General {
                format = f;
            }
        }
        if nombres.len() < 2 {
            return None;
        }
        let nat = nature(m);
        if nat == Some(Nature::Date) || matches!(format, NumberFormat::Date | NumberFormat::Text) {
            return None;
        }
        let taxe = contient(m, MOTS_TAXE);
        // Un prix unitaire à côté d'une quantité ne s'additionne pas.
        let unitaire = contient(m, MOTS_PRIX) && !contient(m, MOTS_TOTAL);
        if nat == Some(Nature::Pourcentage) || matches!(format, NumberFormat::Percent(_)) {
            // Taux de TVA : la moyenne n'a pas de sens.
            return (!taxe).then_some(TotalColonne::Moyenne);
        }
        match nat {
            Some(Nature::Taxe) => {
                // « TVA » : un montant s'additionne, un taux non.
                nombres
                    .iter()
                    .any(|n| n.abs() > 1.0)
                    .then_some(TotalColonne::Somme)
            }
            Some(Nature::Monetaire) if unitaire && avec_quantite => None,
            Some(Nature::Monetaire | Nature::Entier) => Some(TotalColonne::Somme),
            _ if matches!(format, NumberFormat::Currency(_)) && !(unitaire && avec_quantite) => {
                Some(TotalColonne::Somme)
            }
            _ => None,
        }
    }

    /// Applique la proposition : la ligne de total (seulement dans des cellules
    /// vides, en gras, au format de la colonne) et l'en-tête figé. `etiquette`
    /// est le mot écrit devant (« Total », dans la langue de l'interface).
    /// Rend le nombre de cellules écrites.
    pub fn completer_tableau(&mut self, p: &TableauComplete, etiquette: &str) -> usize {
        let sheet = p.sheet;
        if sheet >= self.sheets.len() || p.ligne_total() >= MAX_ROWS || p.entete > p.fin {
            return 0;
        }
        let row = p.ligne_total();
        let mut n = 0;
        for &(c, t) in &p.totaux {
            let at = CellRef::new(row, c);
            if !self.input(sheet, at).trim().is_empty() {
                continue;
            }
            // Le format de la colonne (le premier choisi dans la liste).
            let number = (p.entete + 1..=p.fin)
                .rev()
                .map(|r| self.format(sheet, CellRef::new(r, c)).number)
                .find(|f| *f != NumberFormat::General)
                .unwrap_or(NumberFormat::General);
            self.set_input(sheet, at, &p.formule(c, t));
            let mut f = self.format(sheet, at);
            f.bold = true;
            if f.number == NumberFormat::General {
                f.number = number;
            }
            self.set_format(sheet, at, f);
            n += 1;
        }
        if n > 0
            && let Some(c) = p.etiquette
        {
            let at = CellRef::new(row, c);
            if self.input(sheet, at).trim().is_empty() && !etiquette.trim().is_empty() {
                self.set_input(sheet, at, etiquette);
                let mut f = self.format(sheet, at);
                f.bold = true;
                self.set_format(sheet, at, f);
                n += 1;
            }
        }
        if p.figer {
            let sh = &mut self.sheets[sheet];
            if sh.frozen_rows == 0 && sh.frozen_cols == 0 {
                sh.frozen_rows = p.entete + 1;
            }
        }
        n
    }
}

/// La formule (en majuscules) compte-t-elle une plage de plusieurs lignes
/// sous l'en-tête (`B2:B11`, `$B$2:$B$11`, `B:B`) ?
pub(crate) fn plage_verticale(formule: &str, entete: u32) -> bool {
    formule
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == ':' || ch == '$' || ch == '!'))
        .filter(|t| t.contains(':'))
        .any(|t| {
            let t = t.rsplit('!').next().unwrap_or(t).replace('$', "");
            let Some((a, b)) = t.split_once(':') else {
                return false;
            };
            // Colonnes entières (`B:B`).
            if !a.is_empty()
                && a.chars().all(|ch| ch.is_ascii_alphabetic())
                && b.chars().all(|ch| ch.is_ascii_alphabetic())
            {
                return true;
            }
            match (CellRef::parse(a), CellRef::parse(b)) {
                (Some(x), Some(y)) => x.row != y.row && x.row.max(y.row) > entete,
                _ => false,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::CellFormat;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    fn wb(cells: &[(&str, &str)]) -> Workbook {
        let mut w = Workbook::new();
        for (a, v) in cells {
            w.set_input(0, c(a), v);
        }
        w
    }

    /// Une facture : désignation, quantité, prix unitaire, remise, montant.
    fn facture() -> Workbook {
        wb(&[
            ("A1", "Désignation"),
            ("B1", "Quantité"),
            ("C1", "Prix unitaire"),
            ("D1", "Remise"),
            ("E1", "Montant"),
            ("A2", "Stylos"),
            ("B2", "10"),
            ("C2", "1,5"),
            ("D2", "0,1"),
            ("E2", "=B2*C2*(1-D2)"),
            ("A3", "Cahiers"),
            ("B3", "4"),
            ("C3", "3"),
            ("D3", "0"),
            ("E3", "=B3*C3*(1-D3)"),
            ("A4", "Classeurs"),
            ("B4", "2"),
            ("C4", "6,5"),
            ("D4", "0,2"),
            ("E4", "=B4*C4*(1-D4)"),
        ])
    }

    #[test]
    fn la_facture_recoit_sa_ligne_de_total() {
        let mut w = facture();
        let p = w.tableau_qui_se_complete(0, c("E4"), 40).unwrap();
        assert_eq!((p.entete, p.gauche, p.droite, p.fin), (0, 0, 4, 3));
        // Quantités et montants additionnés, remise moyenne, prix unitaire laissé.
        assert_eq!(
            p.totaux,
            vec![
                (1, TotalColonne::Somme),
                (3, TotalColonne::Moyenne),
                (4, TotalColonne::Somme)
            ]
        );
        assert_eq!(p.etiquette, Some(0));
        assert!(!p.figer);
        assert_eq!(p.sommes_et_moyennes(), (2, 1));
        assert_eq!(
            p.premiere_formule(),
            Some((c("B5"), "=SOMME(B2:B4)".to_string()))
        );
        let n = w.completer_tableau(&p, "Total");
        assert_eq!(n, 4);
        assert_eq!(w.input(0, c("A5")), "Total");
        assert_eq!(w.input(0, c("B5")), "=SOMME(B2:B4)");
        assert_eq!(w.input(0, c("C5")), "");
        assert_eq!(w.input(0, c("D5")), "=MOYENNE(D2:D4)");
        assert_eq!(w.input(0, c("E5")), "=SOMME(E2:E4)");
        assert_eq!(w.value(0, c("B5")), Value::Number(16.0));
        assert!(w.format(0, c("E5")).bold && w.format(0, c("A5")).bold);
        // Une fois complété, plus rien à proposer.
        assert_eq!(w.tableau_qui_se_complete(0, c("E4"), 40), None);
        assert_eq!(w.tableau_qui_se_complete(0, c("B2"), 40), None);
    }

    #[test]
    fn le_total_garde_le_format_de_la_colonne() {
        let mut w = facture();
        for r in 1..=3 {
            let at = CellRef::new(r, 4);
            w.set_format(
                0,
                at,
                CellFormat {
                    number: NumberFormat::Currency(2),
                    ..CellFormat::default()
                },
            );
        }
        let p = w.tableau_qui_se_complete(0, c("A3"), 40).unwrap();
        w.completer_tableau(&p, "Total");
        let f = w.format(0, c("E5"));
        assert_eq!(f.number, NumberFormat::Currency(2));
        assert!(f.bold);
    }

    #[test]
    fn ce_qui_ne_s_additionne_pas_est_laisse() {
        // Dates, années, numéros : pas de total.
        let w = wb(&[
            ("A1", "Date"),
            ("B1", "N°"),
            ("C1", "Année"),
            ("D1", "Taux de TVA"),
            ("A2", "15/03/2026"),
            ("B2", "101"),
            ("C2", "2024"),
            ("D2", "0,2"),
            ("A3", "16/03/2026"),
            ("B3", "102"),
            ("C3", "2025"),
            ("D3", "0,055"),
            ("A4", "17/03/2026"),
            ("B4", "103"),
            ("C4", "2026"),
            ("D4", "0,2"),
        ]);
        assert_eq!(w.tableau_qui_se_complete(0, c("B4"), 40), None);
        // Un « Prix » seul (sans quantité) est un montant : il s'additionne.
        let w = wb(&[
            ("A1", "Article"),
            ("B1", "Prix"),
            ("A2", "Pain"),
            ("B2", "1,2"),
            ("A3", "Lait"),
            ("B3", "0,9"),
            ("A4", "Café"),
            ("B4", "4"),
        ]);
        let p = w.tableau_qui_se_complete(0, c("B4"), 40).unwrap();
        assert_eq!(p.totaux, vec![(1, TotalColonne::Somme)]);
        // Un montant de TVA s'additionne, un taux non.
        let w = wb(&[
            ("A1", "HT"),
            ("B1", "TVA"),
            ("A2", "100"),
            ("B2", "20"),
            ("A3", "50"),
            ("B3", "10"),
            ("A4", "10"),
            ("B4", "2"),
        ]);
        let p = w.tableau_qui_se_complete(0, c("B4"), 40).unwrap();
        assert_eq!(
            p.totaux,
            vec![(0, TotalColonne::Somme), (1, TotalColonne::Somme)]
        );
        // Pas d'étiquette : la première colonne reçoit déjà un total.
        assert_eq!(p.etiquette, None);
    }

    #[test]
    fn rien_quand_la_liste_a_deja_son_total() {
        // Formule de total juste sous la liste.
        let mut w = facture();
        w.set_input(0, c("E5"), "=SUM(E2:E4)");
        assert_eq!(w.tableau_qui_se_complete(0, c("B3"), 40), None);
        // Total après une ligne vide.
        let mut w = facture();
        w.set_input(0, c("E6"), "=SOMME(E2:E4)");
        assert_eq!(w.tableau_qui_se_complete(0, c("B3"), 40), None);
        // Ligne intitulée « Sous-total », sans formule.
        let mut w = facture();
        w.set_input(0, c("A5"), "Sous-total");
        w.set_input(0, c("E5"), "80");
        assert_eq!(w.tableau_qui_se_complete(0, c("B3"), 40), None);
        // Un total de ligne recopié sur chaque ligne n'est pas une ligne de total.
        let mut w = wb(&[("A1", "Jan"), ("B1", "Fév"), ("C1", "Total")]);
        for r in 2..=5 {
            w.set_input(0, c(&format!("A{r}")), "10");
            w.set_input(0, c(&format!("B{r}")), "5");
            w.set_input(0, c(&format!("C{r}")), &format!("=SOMME(A{r}:B{r})"));
        }
        let p = w.tableau_qui_se_complete(0, c("B5"), 40).unwrap();
        assert_eq!(p.totaux, vec![(2, TotalColonne::Somme)]);
        assert!(plage_verticale("=SUM($E$2:$E$9)", 0));
        assert!(plage_verticale("=SOMME('FEUILLE 1'!E:E)", 0));
        assert!(!plage_verticale("=SOMME(A5:B5)", 0));
    }

    #[test]
    fn prudence_sur_les_listes_courtes_et_les_textes() {
        // Deux lignes seulement : trop tôt.
        let w = wb(&[
            ("A1", "Article"),
            ("B1", "Montant"),
            ("A2", "Pain"),
            ("B2", "1"),
            ("A3", "Lait"),
            ("B3", "2"),
        ]);
        assert_eq!(w.tableau_qui_se_complete(0, c("B3"), 40), None);
        // Un texte dans la colonne : pas une colonne de valeurs.
        let w = wb(&[
            ("A1", "Montant"),
            ("A2", "1"),
            ("A3", "gratuit"),
            ("A4", "3"),
            ("A5", "4"),
        ]);
        assert_eq!(w.tableau_qui_se_complete(0, c("A5"), 40), None);
        // Pas d'intitulé en tête : rien.
        let w = wb(&[("A1", "1"), ("A2", "2"), ("A3", "3"), ("A4", "4")]);
        assert_eq!(w.tableau_qui_se_complete(0, c("A4"), 40), None);
        // Cellule vide, feuille absente, bord de la feuille : rien, sans panique.
        let w = facture();
        assert_eq!(w.tableau_qui_se_complete(0, c("H20"), 40), None);
        assert_eq!(w.tableau_qui_se_complete(3, c("B3"), 40), None);
        assert_eq!(
            w.tableau_qui_se_complete(0, CellRef::new(MAX_ROWS - 1, MAX_COLS - 1), 40),
            None
        );
        let mut w = Workbook::new();
        let p = TableauComplete {
            sheet: 7,
            entete: 0,
            gauche: 0,
            droite: 0,
            fin: 3,
            totaux: vec![(0, TotalColonne::Somme)],
            etiquette: None,
            figer: true,
        };
        assert_eq!(w.completer_tableau(&p, "Total"), 0);
        let p = TableauComplete {
            sheet: 0,
            fin: MAX_ROWS - 1,
            ..p
        };
        assert_eq!(w.completer_tableau(&p, "Total"), 0);
    }

    #[test]
    fn longue_liste_en_tete_fige() {
        let mut w = wb(&[("A1", "Libellé"), ("B1", "Montant")]);
        for r in 2..=60 {
            w.set_input(0, c(&format!("A{r}")), "Achat");
            w.set_input(0, c(&format!("B{r}")), "12");
        }
        // L'écran montre 30 lignes : la liste dépasse.
        let p = w.tableau_qui_se_complete(0, c("B60"), 30).unwrap();
        assert!(p.figer);
        assert_eq!(p.ligne_total(), 60);
        w.completer_tableau(&p, "Total");
        assert_eq!(w.sheets[0].frozen_rows, 1);
        assert_eq!(w.input(0, c("B61")), "=SOMME(B2:B60)");
        assert_eq!(w.value(0, c("B61")), Value::Number(708.0));
        // Total et en-tête en place : plus rien.
        assert_eq!(w.tableau_qui_se_complete(0, c("B30"), 30), None);

        // Le total déjà là mais pas l'en-tête : seulement figer.
        let mut w = wb(&[("A1", "Libellé"), ("B1", "Montant")]);
        for r in 2..=60 {
            w.set_input(0, c(&format!("B{r}")), "1");
        }
        w.set_input(0, c("B61"), "=SOMME(B2:B60)");
        let p = w.tableau_qui_se_complete(0, c("B10"), 30).unwrap();
        assert!(p.figer && p.totaux.is_empty() && p.etiquette.is_none());
        assert_eq!(w.completer_tableau(&p, "Total"), 0);
        assert_eq!(w.sheets[0].frozen_rows, 1);

        // Un volet déjà figé n'est pas changé ; un en-tête bas n'est pas figé.
        let mut w = wb(&[("A20", "Libellé"), ("B20", "Montant")]);
        for r in 21..=80 {
            w.set_input(0, c(&format!("B{r}")), "1");
        }
        let p = w.tableau_qui_se_complete(0, c("B80"), 30).unwrap();
        assert!(!p.figer);
        let mut w2 = wb(&[("A1", "Libellé"), ("B1", "Montant")]);
        for r in 2..=60 {
            w2.set_input(0, c(&format!("B{r}")), "1");
        }
        w2.sheets[0].frozen_cols = 1;
        assert!(!w2.tableau_qui_se_complete(0, c("B9"), 30).unwrap().figer);
    }

    #[test]
    fn intitules_dans_les_six_langues() {
        for (qte, montant) in [
            ("Quantity", "Amount"),
            ("Cantidad", "Importe"),
            ("Menge", "Betrag"),
            ("Quantità", "Importo"),
            ("Quantidade", "Valor"),
        ] {
            let w = wb(&[
                ("A1", qte),
                ("B1", montant),
                ("A2", "1"),
                ("B2", "10"),
                ("A3", "2"),
                ("B3", "20"),
                ("A4", "3"),
                ("B4", "30"),
            ]);
            let p = w.tableau_qui_se_complete(0, c("A4"), 40).unwrap();
            assert_eq!(p.totaux.len(), 2, "{qte} / {montant}");
        }
        // « Summe » ou « Totale » déjà en bas : le total est là.
        for mot in ["Summe", "Totale", "Suma", "Soma", "Total"] {
            let mut w = facture();
            w.set_input(0, c("A5"), mot);
            assert_eq!(w.tableau_qui_se_complete(0, c("B2"), 40), None, "{mot}");
        }
    }
}
