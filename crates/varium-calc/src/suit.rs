//! « Le total suit la liste » : un total placé sous une colonne (ou à droite d'une
//! ligne) s'étend tout seul quand on ajoute une valeur au bout de la liste.
//!
//! Le cas classique : `B2:B40` contient des dépenses, `B42` affiche
//! `=SOMME(B2:B40)`. On tape une nouvelle dépense en `B41` (ou on insère une ligne
//! juste au-dessus du total, puis on la remplit) : sans rien faire, la nouvelle
//! valeur serait oubliée du total. [`Workbook::saisir_et_prolonger`] prolonge alors
//! la plage du total jusqu'à `B41` et dit ce qu'il a fait, pour que l'interface
//! puisse l'annoncer (et l'annuler d'un geste).
//!
//! Les règles restent prudentes, pour ne jamais toucher une formule qu'on n'attend
//! pas :
//! - la cellule était vide et reçoit un **nombre** (une date, un montant…), pas un
//!   texte ni une formule ;
//! - la formule est la première cellule remplie **sous** la saisie, dans la même
//!   colonne (ou la première à droite, dans la même ligne) : c'est bien « le total
//!   de la liste » ;
//! - seule une plage d'une seule colonne (ou ligne), d'au moins deux cases, qui
//!   s'arrête **juste avant** la saisie, est prolongée ; une colonne entière
//!   (`B:B`) n'a pas besoin de l'être.

use crate::eval::{is_formula, sheet_resolver};
use crate::format::parse_literal;
use crate::lexer::RefTok;
use crate::refs::CellRef;
use crate::rewrite::{ref_text, rewrite_refs};
use crate::value::Value;
use crate::workbook::Workbook;

/// Un total dont la plage vient d'être prolongée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotalProlonge {
    /// Cellule de la formule.
    pub cellule: CellRef,
    /// Formule avant et après (`=SOMME(B2:B40)` → `=SOMME(B2:B41)`).
    pub avant: String,
    pub apres: String,
}

/// Distance maximale entre la saisie et le total cherché.
const PORTEE: u32 = 1_000;

impl Workbook {
    /// Saisit `input` en `at` comme [`Workbook::set_input`], puis prolonge les
    /// totaux qui suivent la liste (voir le module). Rend les formules modifiées
    /// (vide le plus souvent).
    pub fn saisir_et_prolonger(
        &mut self,
        sheet: usize,
        at: CellRef,
        input: &str,
    ) -> Vec<TotalProlonge> {
        let etait_vide = self.input(sheet, at).trim().is_empty();
        self.set_input(sheet, at, input);
        if !etait_vide || is_formula(input) || !matches!(self.value(sheet, at), Value::Number(_)) {
            return Vec::new();
        }
        let prolonges = self.totaux_a_prolonger(sheet, at);
        for p in &prolonges {
            self.set_input(sheet, p.cellule, &p.apres);
        }
        prolonges
    }

    /// Totaux que la saisie d'un nombre en `at` prolongerait (sans rien modifier).
    pub fn totaux_a_prolonger(&self, sheet: usize, at: CellRef) -> Vec<TotalProlonge> {
        let mut out = Vec::new();
        for vertical in [true, false] {
            if let Some(total) = self.total_suivant(sheet, at, vertical)
                && let Some(apres) = self.prolonger(sheet, total, at, vertical)
            {
                out.push(TotalProlonge {
                    cellule: total,
                    avant: self.input(sheet, total).to_string(),
                    apres,
                });
            }
        }
        out
    }

    /// Première cellule remplie sous `at` (ou à sa droite), si c'est une formule.
    fn total_suivant(&self, sheet: usize, at: CellRef, vertical: bool) -> Option<CellRef> {
        let sh = self.sheets.get(sheet)?;
        // On parcourt les cellules existantes plutôt que les cases une à une.
        let pos = |c: &CellRef| if vertical { c.row } else { c.col };
        let meme_ligne = |c: &CellRef| {
            if vertical {
                c.col == at.col
            } else {
                c.row == at.row
            }
        };
        let depart = pos(&at);
        let (cellule, contenu) = sh
            .cells
            .iter()
            .filter(|(c, cell)| {
                meme_ligne(c)
                    && pos(c) > depart
                    && pos(c) - depart <= PORTEE
                    && !cell.input.trim().is_empty()
            })
            .min_by_key(|(c, _)| pos(c))?;
        is_formula(&contenu.input).then_some(*cellule)
    }

    /// Formule `total` dont les plages qui s'arrêtent juste avant `at` sont
    /// prolongées jusqu'à `at` ; `None` s'il n'y en a aucune.
    fn prolonger(
        &self,
        sheet: usize,
        total: CellRef,
        at: CellRef,
        vertical: bool,
    ) -> Option<String> {
        let input = self.input(sheet, total);
        let resolver = sheet_resolver(&self.sheets);
        let mut change = false;
        let apres = rewrite_refs(input, |r: &RefTok, prefix| {
            let meme_feuille = match &r.sheet {
                None => true,
                Some(p) => resolver.get(&p.name.to_lowercase()) == Some(&sheet),
            };
            let end = r.end?;
            if !meme_feuille || r.start.all_rows || r.start.all_cols || end.all_rows || end.all_cols
            {
                return None;
            }
            let (mut s, mut e) = (r.start, end);
            if vertical {
                if s.col != at.col || e.col != at.col {
                    return None;
                }
                if s.row > e.row {
                    std::mem::swap(&mut s, &mut e);
                }
                if s.row == e.row || e.row.checked_add(1) != Some(at.row) {
                    return None;
                }
                e.row = at.row;
            } else {
                if s.row != at.row || e.row != at.row {
                    return None;
                }
                if s.col > e.col {
                    std::mem::swap(&mut s, &mut e);
                }
                if s.col == e.col || e.col.checked_add(1) != Some(at.col) {
                    return None;
                }
                e.col = at.col;
            }
            change = true;
            Some(ref_text(prefix, s, Some(e)))
        });
        change.then_some(apres)
    }
}

/// La saisie serait-elle un nombre (sans la poser) ? Pour l'interface, qui veut
/// savoir s'il vaut la peine d'annoncer quelque chose.
pub fn saisie_numerique(input: &str) -> bool {
    !is_formula(input) && matches!(parse_literal(input.trim()).0, Value::Number(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    /// Dépenses en B2:B4, une ligne vide, le total en B6.
    fn depenses() -> Workbook {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "Dépense");
        wb.set_input(0, c("B1"), "Montant");
        for (i, v) in ["12", "30", "8"].iter().enumerate() {
            wb.set_input(0, CellRef::new(i as u32 + 1, 1), v);
        }
        wb.set_input(0, c("A6"), "Total");
        wb.set_input(0, c("B6"), "=SOMME(B2:B4)");
        wb
    }

    #[test]
    fn une_nouvelle_ligne_rejoint_le_total() {
        let mut wb = depenses();
        let p = wb.saisir_et_prolonger(0, c("B5"), "50");
        assert_eq!(
            p,
            vec![TotalProlonge {
                cellule: c("B6"),
                avant: "=SOMME(B2:B4)".into(),
                apres: "=SOMME(B2:B5)".into(),
            }]
        );
        assert_eq!(wb.input(0, c("B6")), "=SOMME(B2:B5)");
        assert_eq!(wb.value(0, c("B6")), Value::Number(100.0));
    }

    #[test]
    fn apres_insertion_d_une_ligne_au_dessus_du_total() {
        // Liste collée au total : on insère une ligne juste au-dessus.
        let mut wb2 = Workbook::new();
        for (i, v) in ["12", "30", "8"].iter().enumerate() {
            wb2.set_input(0, CellRef::new(i as u32 + 1, 1), v);
        }
        wb2.set_input(0, c("B5"), "=SUM(B2:B4)");
        wb2.insert_rows(0, 4, 1);
        assert_eq!(wb2.input(0, c("B6")), "=SUM(B2:B4)");
        let p = wb2.saisir_et_prolonger(0, c("B5"), "1 000 €");
        assert_eq!(p.len(), 1);
        assert_eq!(wb2.input(0, c("B6")), "=SUM(B2:B5)");
        assert_eq!(wb2.value(0, c("B6")), Value::Number(1050.0));
    }

    #[test]
    fn garde_les_dollars_le_prefixe_et_les_autres_references() {
        let mut wb = depenses();
        wb.set_input(
            0,
            c("B6"),
            "=SOMME('Feuille 1'!$B$2:$B$4)/NB(B2:B4)+B2+SOMME(C2:C4)",
        );
        let nom = wb.sheets[0].name.clone();
        assert_eq!(nom, "Feuille 1");
        wb.saisir_et_prolonger(0, c("B5"), "4");
        assert_eq!(
            wb.input(0, c("B6")),
            "=SOMME('Feuille 1'!$B$2:$B$5)/NB(B2:B5)+B2+SOMME(C2:C4)"
        );
    }

    #[test]
    fn total_a_droite_d_une_ligne() {
        let mut wb = Workbook::new();
        wb.set_input(0, c("B2"), "10");
        wb.set_input(0, c("C2"), "20");
        wb.set_input(0, c("F2"), "=SOMME(B2:C2)");
        let p = wb.saisir_et_prolonger(0, c("D2"), "5");
        assert_eq!(p.len(), 1);
        assert_eq!(wb.input(0, c("F2")), "=SOMME(B2:D2)");
    }

    #[test]
    fn rien_ne_change_quand_ce_n_est_pas_le_bout_de_la_liste() {
        // Un texte : pas un montant.
        let mut wb = depenses();
        assert!(wb.saisir_et_prolonger(0, c("B5"), "à voir").is_empty());
        assert_eq!(wb.input(0, c("B6")), "=SOMME(B2:B4)");

        // Une formule tapée au bout de la liste.
        let mut wb = depenses();
        assert!(wb.saisir_et_prolonger(0, c("B5"), "=B2*2").is_empty());

        // Une cellule qui n'était pas vide (on corrige une valeur existante).
        let mut wb = depenses();
        wb.set_input(0, c("B5"), "1");
        wb.set_input(0, c("B6"), "=SOMME(B2:B4)");
        assert!(wb.saisir_et_prolonger(0, c("B5"), "2").is_empty());

        // Une valeur entre la saisie et la formule : ce n'est plus son total.
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "Notes");
        wb.set_input(0, c("B7"), "=SOMME(B2:B4)");
        assert!(wb.saisir_et_prolonger(0, c("B5"), "3").is_empty());

        // La plage ne s'arrête pas juste avant la saisie.
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "=SOMME(B2:B3)");
        assert!(wb.saisir_et_prolonger(0, c("B5"), "3").is_empty());

        // Une seule case, une plage de plusieurs colonnes, une colonne entière.
        for f in ["=B4*2", "=SOMME(B4:B4)", "=SOMME(A2:B4)", "=SOMME(B:B)"] {
            let mut wb = depenses();
            wb.set_input(0, c("B7"), f);
            wb.set_input(0, c("B6"), "");
            assert!(wb.saisir_et_prolonger(0, c("B5"), "3").is_empty(), "{f}");
            assert_eq!(wb.input(0, c("B7")), f.replace("somme", "SOMME"));
        }

        // Une plage d'une autre feuille.
        let mut wb = depenses();
        wb.add_sheet();
        let autre = wb.sheets[1].name.clone();
        let f = format!("=SOMME('{autre}'!B2:B4)");
        wb.set_input(0, c("B6"), &f);
        assert!(wb.saisir_et_prolonger(0, c("B5"), "3").is_empty());
    }

    #[test]
    fn saisie_hors_limites_et_feuille_absente() {
        let mut wb = depenses();
        assert!(
            wb.saisir_et_prolonger(9, c("B5"), "3").is_empty(),
            "feuille inexistante"
        );
        assert!(wb.totaux_a_prolonger(0, c("B1")).is_empty());
        assert!(saisie_numerique("12,5"));
        assert!(saisie_numerique("15/03/2026"));
        assert!(!saisie_numerique("bonjour"));
        assert!(!saisie_numerique("=A1"));
    }
}
