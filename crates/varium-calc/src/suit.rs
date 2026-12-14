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
//!
//! Le total suit aussi l'**intitulé** : un nombre tapé dans la case vide juste
//! sous l'intitulé d'une liste (une ligne insérée en tête, puis remplie) rejoint
//! le total placé plus bas, qui partait jusque-là de la valeur suivante. Mêmes
//! précautions que la relecture ([`Workbook::total_incomplet`]) : un intitulé en
//! texte juste au-dessus, une année sous un titre reste un intitulé, et la
//! saisie doit être la **seule** valeur que le total oublie.

use crate::eval::{is_formula, sheet_resolver};
use crate::format::parse_literal;
use crate::lexer::{Kind, Op, RefTok, tokenize};
use crate::refs::{Addr, CellRef, Range};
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
        let mut prolonges = self.totaux_a_prolonger(sheet, at);
        for p in &prolonges {
            self.set_input(sheet, p.cellule, &p.apres);
        }
        // En tête de liste, dans le sens où rien n'a encore été prolongé.
        for vertical in [true, false] {
            let deja = prolonges.iter().any(|p| {
                if vertical {
                    p.cellule.col == at.col && p.cellule.row > at.row
                } else {
                    p.cellule.row == at.row && p.cellule.col > at.col
                }
            });
            if deja {
                continue;
            }
            if let Some(p) = self.total_en_tete(sheet, at, vertical) {
                self.set_input(sheet, p.cellule, &p.apres);
                prolonges.push(p);
            }
        }
        prolonges
    }

    /// « Le total suit aussi l'intitulé » : le nombre qu'on vient de poser en
    /// `at`, sous un intitulé, est-il la seule valeur qu'oublie le total de la
    /// liste qui commence juste après ? Le total est la première formule sous
    /// `at` (ou à sa droite), séparée de lui seulement par des nombres et des
    /// cases vides — un texte en chemin annonce une autre liste.
    fn total_en_tete(&self, sheet: usize, at: CellRef, vertical: bool) -> Option<TotalProlonge> {
        let sh = self.sheets.get(sheet)?;
        let pos = |c: &CellRef| if vertical { c.row } else { c.col };
        let meme_ligne = |c: &CellRef| {
            if vertical {
                c.col == at.col
            } else {
                c.row == at.row
            }
        };
        let depart = pos(&at);
        let mut suivantes: Vec<(&CellRef, &str)> = sh
            .cells
            .iter()
            .filter(|(c, cell)| {
                meme_ligne(c)
                    && pos(c) > depart
                    && pos(c) - depart <= PORTEE
                    && !cell.input.trim().is_empty()
            })
            .map(|(c, cell)| (c, cell.input.as_str()))
            .collect();
        suivantes.sort_unstable_by_key(|(c, _)| pos(c));
        // La valeur juste après la saisie ouvre la liste comptée.
        let (premiere, _) = suivantes.first()?;
        if pos(premiere) != depart + 1 {
            return None;
        }
        let mut total = None;
        for (c, saisie) in suivantes {
            if is_formula(saisie) {
                total = Some(*c);
                break;
            }
            if !matches!(self.value(sheet, *c), Value::Number(_)) {
                return None;
            }
        }
        let total = total?;
        let t = self.total_incomplet(sheet, total)?;
        (t.place == PlaceOubli::Debut && t.oubliees == [at]).then(|| TotalProlonge {
            cellule: total,
            avant: self.input(sheet, total).to_string(),
            apres: t.apres,
        })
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

/// Un total qui ne compte pas toute sa liste : des valeurs tapées entre la fin
/// de la plage et le total (« B41 n'est pas compté dans le total B42 ») — arrive
/// quand on colle des lignes au bout d'une liste, qu'on recopie vers le bas
/// jusqu'au total, ou qu'on a désactivé « Le total suit la liste » ; des valeurs
/// juste sous l'intitulé, avant le début de la plage (ligne insérée en tête,
/// tri) ; ou une ligne sautée dans une somme en chaîne (`=B2+B3+B5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotalIncomplet {
    /// Cellule de la formule.
    pub cellule: CellRef,
    /// Valeurs oubliées, dans l'ordre (au moins une).
    pub oubliees: Vec<CellRef>,
    /// Formule corrigée, la plage prolongée jusqu'à la dernière valeur oubliée
    /// (ou jusqu'à la première, ou les cases sautées ajoutées).
    pub apres: String,
    /// Où sont les valeurs oubliées par rapport à la liste comptée.
    pub place: PlaceOubli,
}

/// Où se trouvent les valeurs qu'un total oublie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceOubli {
    /// Après la plage (collées ou tapées au bout de la liste).
    Fin,
    /// Avant la plage, sous l'intitulé (ligne insérée en tête, tri).
    Debut,
    /// Sautées au milieu d'une somme en chaîne (`=B2+B3+B5`).
    Milieu,
    /// Au début et à la fin à la fois.
    Plusieurs,
}

impl Workbook {
    /// Les totaux incomplets d'une feuille (voir [`TotalIncomplet`]), triés par
    /// position. Règles prudentes, comme pour « Le total suit la liste » : plage
    /// d'une seule colonne (ou ligne), d'au moins deux cases, sur la même feuille,
    /// dans la colonne du total et au-dessus de lui (ou dans sa ligne, à sa
    /// gauche) ; entre la fin de la plage et le total, rien que des **nombres
    /// tapés** (des cases vides tolérées, mais aucun texte ni aucune formule, qui
    /// signaleraient un sous-total ou un intitulé) ; et la formule ne doit pas déjà
    /// utiliser ces valeurs autrement (`=SOMME(B2:B40)-B41`).
    pub fn totaux_incomplets(&self, sheet: usize) -> Vec<TotalIncomplet> {
        let Some(sh) = self.sheets.get(sheet) else {
            return Vec::new();
        };
        let mut out: Vec<TotalIncomplet> = sh
            .cells
            .iter()
            .filter(|(_, cell)| is_formula(&cell.input))
            .filter_map(|(at, _)| self.total_incomplet(sheet, *at))
            .collect();
        out.sort_unstable_by_key(|t| t.cellule);
        out
    }

    /// « Le total suit la liste » après un collage ou une recopie : prolonge les
    /// totaux qui oublient des valeurs **toutes** posées dans `zone` (la zone
    /// collée ou recopiée). Un total qui oubliait déjà une valeur hors de la zone
    /// n'est pas touché : la relecture le signalera. Rend les formules modifiées.
    pub fn prolonger_totaux_vers(&mut self, sheet: usize, zone: Range) -> Vec<TotalProlonge> {
        let (r0, r1) = (
            zone.start.row.min(zone.end.row),
            zone.start.row.max(zone.end.row),
        );
        let (c0, c1) = (
            zone.start.col.min(zone.end.col),
            zone.start.col.max(zone.end.col),
        );
        let dans = |c: &CellRef| (r0..=r1).contains(&c.row) && (c0..=c1).contains(&c.col);
        let prolonges: Vec<TotalProlonge> = self
            .totaux_incomplets(sheet)
            .into_iter()
            .filter(|t| t.oubliees.iter().all(dans))
            .map(|t| TotalProlonge {
                cellule: t.cellule,
                avant: self.input(sheet, t.cellule).to_string(),
                apres: t.apres,
            })
            .collect();
        for p in &prolonges {
            self.set_input(sheet, p.cellule, &p.apres);
        }
        prolonges
    }

    /// Le total en `total` est-il incomplet ? Voir [`Workbook::totaux_incomplets`].
    pub fn total_incomplet(&self, sheet: usize, total: CellRef) -> Option<TotalIncomplet> {
        let input = self.input(sheet, total);
        if !is_formula(input) {
            return None;
        }
        let resolver = sheet_resolver(&self.sheets);
        let meme_feuille = |r: &RefTok| match &r.sheet {
            None => true,
            Some(p) => resolver.get(&p.name.to_lowercase()) == Some(&sheet),
        };
        // Les rectangles déjà lus par la formule (feuille courante).
        let mut lus: Vec<(CellRef, CellRef)> = Vec::new();
        let _ = rewrite_refs(input, |r, _| {
            if meme_feuille(r) {
                let e = r.end.unwrap_or(r.start);
                let (a, b) = (r.start.cell(), e.cell());
                let (r0, r1) = (a.row.min(b.row), a.row.max(b.row));
                let (c0, c1) = (a.col.min(b.col), a.col.max(b.col));
                // Une colonne entière (`B:B`) couvre toutes les lignes.
                let (r0, r1) = if r.start.all_rows || e.all_rows {
                    (0, u32::MAX)
                } else {
                    (r0, r1)
                };
                let (c0, c1) = if r.start.all_cols || e.all_cols {
                    (0, u32::MAX)
                } else {
                    (c0, c1)
                };
                lus.push((CellRef::new(r0, c0), CellRef::new(r1, c1)));
            }
            None
        });
        let deja_lue = |c: CellRef| {
            lus.iter()
                .any(|(a, b)| (a.row..=b.row).contains(&c.row) && (a.col..=b.col).contains(&c.col))
        };
        if let Some(t) = self.total_en_chaine(sheet, total, input, &meme_feuille) {
            return Some(t);
        }
        let mut oubliees: Vec<CellRef> = Vec::new();
        let (mut en_tete, mut en_fin) = (false, false);
        let apres = rewrite_refs(input, |r: &RefTok, prefix| {
            let end = r.end?;
            if !meme_feuille(r)
                || r.start.all_rows
                || r.start.all_cols
                || end.all_rows
                || end.all_cols
            {
                return None;
            }
            let (mut s, mut e) = (r.start, end);
            let vertical = s.col == e.col && s.col == total.col && s.row != e.row;
            let horizontal = s.row == e.row && s.row == total.row && s.col != e.col;
            if !vertical && !horizontal {
                return None;
            }
            let (premier, debut, fin) = if vertical {
                if s.row > e.row {
                    std::mem::swap(&mut s, &mut e);
                }
                (s.row, e.row, total.row)
            } else {
                if s.col > e.col {
                    std::mem::swap(&mut s, &mut e);
                }
                (s.col, e.col, total.col)
            };
            // La plage doit se trouver avant le total (au-dessus ou à gauche).
            if fin <= debut {
                return None;
            }
            let pos = |i: u32| {
                if vertical {
                    CellRef::new(i, total.col)
                } else {
                    CellRef::new(total.row, i)
                }
            };
            let nombre_tape = |c: CellRef| {
                let saisie = self.input(sheet, c);
                !is_formula(saisie) && matches!(self.value(sheet, c), Value::Number(_))
            };

            // Fin de liste : des nombres tapés entre la plage et le total.
            let mut bas = Vec::new();
            if fin - debut > 1 && fin - debut <= PORTEE {
                for i in debut + 1..fin {
                    let c = pos(i);
                    if self.input(sheet, c).trim().is_empty() {
                        continue;
                    }
                    if !nombre_tape(c) || deja_lue(c) {
                        bas.clear();
                        break;
                    }
                    bas.push(c);
                }
            }

            // Tête de liste : des nombres tapés juste au-dessus de la plage (à
            // gauche en ligne), d'un seul tenant, sous un intitulé en texte.
            // Sans intitulé (bord de la feuille, case vide, formule), rien : le
            // nombre du dessus peut être un budget ou un report voulu à part.
            let mut haut = Vec::new();
            let mut i = premier;
            let sous_intitule = loop {
                if i == 0 || premier - i >= PORTEE {
                    break false;
                }
                i -= 1;
                let c = pos(i);
                let saisie = self.input(sheet, c);
                if saisie.trim().is_empty() || is_formula(saisie) {
                    break false;
                }
                match self.value(sheet, c) {
                    Value::Text(_) => break true,
                    Value::Number(_) if !deja_lue(c) => haut.push(c),
                    _ => break false,
                }
            };
            if !sous_intitule {
                haut.clear();
            }
            // Une année tapée sous le titre (« Ventes » puis 2024) est un
            // intitulé, pas une valeur, sauf si la liste elle-même est faite
            // d'années.
            let annee = |c: CellRef| {
                matches!(self.value(sheet, c), Value::Number(n)
                    if n.fract() == 0.0 && (1900.0..=2100.0).contains(&n))
            };
            if haut.last().is_some_and(|&c| annee(c)) && !annee(pos(premier)) {
                haut.pop();
            }

            if haut.is_empty() && bas.is_empty() {
                return None;
            }
            if let Some(&premiere) = haut.last() {
                en_tete = true;
                if vertical {
                    s.row = premiere.row;
                } else {
                    s.col = premiere.col;
                }
            }
            if let Some(&derniere) = bas.last() {
                en_fin = true;
                if vertical {
                    e.row = derniere.row;
                } else {
                    e.col = derniere.col;
                }
            }
            for c in haut.into_iter().chain(bas) {
                if !oubliees.contains(&c) {
                    oubliees.push(c);
                }
            }
            Some(ref_text(prefix, s, Some(e)))
        });
        if oubliees.is_empty() {
            return None;
        }
        oubliees.sort_unstable();
        Some(TotalIncomplet {
            cellule: total,
            oubliees,
            apres,
            place: match (en_tete, en_fin) {
                (true, false) => PlaceOubli::Debut,
                (false, true) => PlaceOubli::Fin,
                _ => PlaceOubli::Plusieurs,
            },
        })
    }

    /// Un total écrit en chaîne (`=B2+B3+B5`) qui saute une ligne de sa liste :
    /// au moins trois cellules seules de la même feuille, dans la colonne du
    /// total et au-dessus de lui (ou dans sa ligne, à sa gauche), écrites dans
    /// l'ordre et reliées par `+` uniquement ; chaque case sautée est vide ou un
    /// nombre tapé (jamais un texte ni une formule), et les cases oubliées sont
    /// moins nombreuses que la moitié des cases comptées (`=B2+B4+B6`, une ligne
    /// sur deux, est voulu). La correction ajoute les cases oubliées à leur place.
    fn total_en_chaine(
        &self,
        sheet: usize,
        total: CellRef,
        input: &str,
        meme_feuille: &dyn Fn(&RefTok) -> bool,
    ) -> Option<TotalIncomplet> {
        let toks = tokenize(input);
        if toks.len() < 5 || toks.len().is_multiple_of(2) {
            return None;
        }
        // (fin du jeton dans le texte, adresse)
        let mut refs: Vec<(usize, Addr)> = Vec::new();
        for (k, t) in toks.iter().enumerate() {
            match (&t.kind, k % 2) {
                (Kind::Ref(r), 0) if r.end.is_none() && meme_feuille(r) => {
                    if r.start.all_rows || r.start.all_cols {
                        return None;
                    }
                    refs.push((t.end, r.start));
                }
                (Kind::Op(Op::Add), 1) => {}
                _ => return None,
            }
        }
        let vertical = refs
            .iter()
            .all(|(_, a)| a.col == total.col && a.row < total.row);
        let horizontal = refs
            .iter()
            .all(|(_, a)| a.row == total.row && a.col < total.col);
        let rang = |a: &Addr| if vertical { a.row } else { a.col };
        if !(vertical || horizontal) || refs.windows(2).any(|w| rang(&w[0].1) >= rang(&w[1].1)) {
            return None;
        }
        let premier = rang(&refs[0].1);
        let dernier = rang(&refs[refs.len() - 1].1);
        if dernier - premier > PORTEE {
            return None;
        }
        let mut oubliees = Vec::new();
        let mut apres = String::with_capacity(input.len() + 8);
        let mut copie = 0;
        for w in refs.windows(2) {
            let ((fin, a), (_, b)) = (w[0], w[1]);
            apres.push_str(input.get(copie..fin)?);
            copie = fin;
            for i in rang(&a) + 1..rang(&b) {
                let mut x = a;
                if vertical {
                    x.row = i;
                } else {
                    x.col = i;
                }
                let c = x.cell();
                let saisie = self.input(sheet, c);
                if saisie.trim().is_empty() {
                    continue;
                }
                if is_formula(saisie) || !matches!(self.value(sheet, c), Value::Number(_)) {
                    return None;
                }
                oubliees.push(c);
                apres.push('+');
                apres.push_str(&x.text());
            }
        }
        apres.push_str(input.get(copie..)?);
        if oubliees.is_empty() || oubliees.len() * 2 >= refs.len() {
            return None;
        }
        Some(TotalIncomplet {
            cellule: total,
            oubliees,
            apres,
            place: PlaceOubli::Milieu,
        })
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

    #[test]
    fn total_qui_oublie_la_fin_de_la_liste() {
        // Deux lignes collées au bout de la liste, sans prolonger le total.
        let mut wb = depenses();
        wb.set_input(0, c("B5"), "50");
        wb.set_input(0, c("B6"), "=SOMME(B2:B4)");
        wb.insert_rows(0, 5, 1);
        wb.set_input(0, c("B6"), "7");
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B2:B4)");
        let t = wb.totaux_incomplets(0);
        assert_eq!(
            t,
            vec![TotalIncomplet {
                cellule: c("B7"),
                oubliees: vec![c("B5"), c("B6")],
                apres: "=SOMME(B2:B6)".into(),
                place: PlaceOubli::Fin,
            }]
        );
        assert_eq!(wb.total_incomplet(0, c("B7")), Some(t[0].clone()));
    }

    #[test]
    fn total_incomplet_avec_trou_dollars_et_ligne() {
        // Une case vide tolérée entre la plage et la valeur oubliée.
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "");
        wb.set_input(0, c("B7"), "=SUM($B$2:$B$4)");
        wb.set_input(0, c("B6"), "9");
        assert_eq!(wb.totaux_incomplets(0)[0].apres, "=SUM($B$2:$B$6)");
        // En ligne : total à droite.
        let mut wb = Workbook::new();
        for (col, v) in ["10", "20", "30"].iter().enumerate() {
            wb.set_input(0, CellRef::new(1, col as u32 + 1), v);
        }
        wb.set_input(0, c("F2"), "=SOMME(B2:C2)");
        let t = wb.totaux_incomplets(0);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].oubliees, vec![c("D2")]);
        assert_eq!(t[0].apres, "=SOMME(B2:D2)");
    }

    #[test]
    fn totaux_complets_ou_douteux_pas_signales() {
        // Liste complète.
        assert!(depenses().totaux_incomplets(0).is_empty());
        let cas: &[(&str, &str)] = &[
            // Un intitulé ou un sous-total entre la plage et le total.
            ("Sous-total", "=SOMME(B2:B4)"),
            ("=SOMME(B2:B4)", "=SOMME(B2:B4)"),
            // La valeur est déjà utilisée par la formule.
            ("3", "=SOMME(B2:B4)-B5"),
            ("3", "=SOMME(B2:B4)+SOMME(B5:B5)"),
            // Colonne entière, une seule case, autre colonne, plusieurs colonnes.
            ("3", "=SOMME(B:B)"),
            ("3", "=B4*2"),
            ("3", "=SOMME(C2:C4)"),
            ("3", "=SOMME(A2:B4)"),
            // Une formule sans plage.
            ("3", "=1+2"),
        ];
        for (entre, total) in cas {
            let mut wb = depenses();
            wb.set_input(0, c("B5"), entre);
            wb.set_input(0, c("B6"), total);
            assert!(wb.totaux_incomplets(0).is_empty(), "{entre} / {total}");
        }
        // Une plage d'une autre feuille ; une feuille absente.
        let mut wb = depenses();
        wb.add_sheet();
        let autre = wb.sheets[1].name.clone();
        wb.set_input(0, c("B5"), "3");
        wb.set_input(0, c("B6"), &format!("=SOMME('{autre}'!B2:B4)"));
        assert!(wb.totaux_incomplets(0).is_empty());
        assert!(wb.totaux_incomplets(9).is_empty());
        assert_eq!(wb.total_incomplet(0, c("A1")), None);
    }

    #[test]
    fn coller_au_bout_de_la_liste_prolonge_le_total() {
        // Deux montants collés en B5:B6, le total juste dessous (insertion faite avant).
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "");
        wb.set_input(0, c("B7"), "=SOMME(B2:B4)");
        wb.set_input(0, c("A5"), "Taxi");
        wb.set_input(0, c("B5"), "20");
        wb.set_input(0, c("A6"), "Train");
        wb.set_input(0, c("B6"), "45");
        let zone = Range {
            start: c("A5"),
            end: c("B6"),
        };
        let p = wb.prolonger_totaux_vers(0, zone);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].avant, "=SOMME(B2:B4)");
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B2:B6)");
        assert_eq!(wb.value(0, c("B7")), Value::Number(115.0));
        // Une seconde fois : plus rien à faire.
        assert!(wb.prolonger_totaux_vers(0, zone).is_empty());
    }

    #[test]
    fn coller_ailleurs_ne_touche_pas_le_total() {
        // Une valeur oubliée hors de la zone collée : le total reste tel quel.
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "");
        wb.set_input(0, c("B7"), "=SOMME(B2:B4)");
        wb.set_input(0, c("B5"), "20");
        wb.set_input(0, c("B6"), "45");
        let zone = Range {
            start: c("B6"),
            end: c("B6"),
        };
        assert!(wb.prolonger_totaux_vers(0, zone).is_empty());
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B2:B4)");
        assert!(wb.prolonger_totaux_vers(5, zone).is_empty());
    }

    #[test]
    fn total_qui_oublie_la_tete_de_la_liste() {
        // Une ligne insérée sous l'intitulé, puis remplie : le total part trop bas.
        let mut wb = depenses();
        wb.insert_rows(0, 1, 1);
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B3:B5)");
        wb.set_input(0, c("A2"), "Loyer");
        wb.set_input(0, c("B2"), "700");
        let t = wb.totaux_incomplets(0);
        assert_eq!(
            t,
            vec![TotalIncomplet {
                cellule: c("B7"),
                oubliees: vec![c("B2")],
                apres: "=SOMME(B2:B5)".into(),
                place: PlaceOubli::Debut,
            }]
        );
        // Collée en tête : le total suit aussi.
        let zone = Range {
            start: c("A2"),
            end: c("B2"),
        };
        assert_eq!(wb.prolonger_totaux_vers(0, zone).len(), 1);
        assert_eq!(wb.value(0, c("B7")), Value::Number(750.0));
        assert!(wb.totaux_incomplets(0).is_empty());
    }

    #[test]
    fn une_valeur_tapee_sous_l_intitule_rejoint_le_total() {
        // Ligne insérée sous l'intitulé, puis la valeur tapée : le total suit.
        let mut wb = depenses();
        wb.insert_rows(0, 1, 1);
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B3:B5)");
        wb.set_input(0, c("A2"), "Loyer");
        let p = wb.saisir_et_prolonger(0, c("B2"), "700");
        assert_eq!(
            p,
            vec![TotalProlonge {
                cellule: c("B7"),
                avant: "=SOMME(B3:B5)".into(),
                apres: "=SOMME(B2:B5)".into(),
            }]
        );
        assert_eq!(wb.value(0, c("B7")), Value::Number(750.0));
        assert!(wb.totaux_incomplets(0).is_empty());

        // En ligne : intitulé à gauche, total à droite.
        let mut wb = Workbook::new();
        wb.set_input(0, c("A2"), "Ventes");
        wb.set_input(0, c("C2"), "20");
        wb.set_input(0, c("D2"), "30");
        wb.set_input(0, c("E2"), "=SUM($C2:$D2)");
        let p = wb.saisir_et_prolonger(0, c("B2"), "10");
        assert_eq!(p.len(), 1);
        assert_eq!(wb.input(0, c("E2")), "=SUM($B2:$D2)");
        assert_eq!(wb.value(0, c("E2")), Value::Number(60.0));
    }

    #[test]
    fn tete_de_liste_prudente_a_la_saisie() {
        // Sans intitulé au-dessus (bord de la feuille) : rien.
        let mut wb = Workbook::new();
        wb.set_input(0, c("B2"), "12");
        wb.set_input(0, c("B3"), "30");
        wb.set_input(0, c("B4"), "=SOMME(B2:B3)");
        assert!(wb.saisir_et_prolonger(0, c("B1"), "5").is_empty());
        assert_eq!(wb.input(0, c("B4")), "=SOMME(B2:B3)");

        // Une année sous le titre reste un intitulé.
        let mut wb = depenses();
        wb.insert_rows(0, 1, 1);
        assert!(wb.saisir_et_prolonger(0, c("B2"), "2024").is_empty());
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B3:B5)");

        // Une case vide entre la saisie et la liste : ce n'est pas la tête.
        let mut wb = depenses();
        wb.insert_rows(0, 1, 2);
        assert_eq!(wb.input(0, c("B8")), "=SOMME(B4:B6)");
        assert!(wb.saisir_et_prolonger(0, c("B2"), "7").is_empty());
        assert_eq!(wb.input(0, c("B8")), "=SOMME(B4:B6)");

        // Le total oubliait déjà autre chose : on ne touche à rien.
        let mut wb = depenses();
        wb.set_input(0, c("B2"), "");
        wb.set_input(0, c("B5"), "9");
        wb.set_input(0, c("B6"), "=SOMME(B3:B4)");
        assert!(wb.saisir_et_prolonger(0, c("B2"), "1").is_empty());
        assert_eq!(wb.input(0, c("B6")), "=SOMME(B3:B4)");

        // Un texte entre la saisie et le total : autre liste.
        let mut wb = Workbook::new();
        wb.set_input(0, c("B1"), "Montant");
        wb.set_input(0, c("B3"), "4");
        wb.set_input(0, c("B4"), "Sous-liste");
        wb.set_input(0, c("B5"), "=SOMME(B3:B3)");
        assert!(wb.saisir_et_prolonger(0, c("B2"), "1").is_empty());

        // Un texte ou une formule tapés sous l'intitulé : rien.
        let mut wb = depenses();
        wb.insert_rows(0, 1, 1);
        assert!(wb.saisir_et_prolonger(0, c("B2"), "loyer").is_empty());
        let mut wb = depenses();
        wb.insert_rows(0, 1, 1);
        assert!(wb.saisir_et_prolonger(0, c("B2"), "=1+1").is_empty());
        assert_eq!(wb.input(0, c("B7")), "=SOMME(B3:B5)");
    }

    #[test]
    fn total_qui_oublie_la_tete_et_la_fin() {
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "=SOMME(B3:B4)");
        wb.set_input(0, c("B5"), "4");
        let t = wb.totaux_incomplets(0);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].oubliees, vec![c("B2"), c("B5")]);
        assert_eq!(t[0].apres, "=SOMME(B2:B5)");
        assert_eq!(t[0].place, PlaceOubli::Plusieurs);
        // En ligne : intitulé à gauche, première valeur oubliée.
        let mut wb = Workbook::new();
        wb.set_input(0, c("A2"), "Ventes");
        for (col, v) in ["10", "20", "30"].iter().enumerate() {
            wb.set_input(0, CellRef::new(1, col as u32 + 1), v);
        }
        wb.set_input(0, c("E2"), "=SUM($C2:$D2)");
        let t = wb.totaux_incomplets(0);
        assert_eq!(t[0].apres, "=SUM($B2:$D2)");
        assert_eq!(t[0].place, PlaceOubli::Debut);
    }

    #[test]
    fn tete_de_liste_douteuse_pas_signalee() {
        let cas: &[(&str, &str, &str)] = &[
            // Pas d'intitulé au-dessus : un budget ou un report voulu à part.
            ("", "1000", "=SOMME(B3:B4)"),
            // Une case vide entre l'intitulé et la valeur.
            ("Montant", "", "=SOMME(B3:B4)"),
            // Une formule (sous-total, report) au-dessus.
            ("Montant", "=1+1", "=SOMME(B3:B4)"),
            // La valeur est déjà comptée autrement.
            ("Montant", "12", "=B2+SOMME(B3:B4)"),
            ("Montant", "12", "=SOMME(B3:B4)-B2"),
            // Une année sous le titre est un intitulé.
            ("Ventes", "2024", "=SOMME(B3:B4)"),
        ];
        for (b1, b2, total) in cas {
            let mut wb = Workbook::new();
            wb.set_input(0, c("B1"), b1);
            wb.set_input(0, c("B2"), b2);
            wb.set_input(0, c("B3"), "30");
            wb.set_input(0, c("B4"), "8");
            wb.set_input(0, c("B5"), total);
            assert!(wb.totaux_incomplets(0).is_empty(), "{b1} / {b2} / {total}");
        }
        // Une liste d'années reste une liste : l'année oubliée est signalée.
        let mut wb = Workbook::new();
        wb.set_input(0, c("B1"), "Année");
        for (r, v) in ["2021", "2022", "2023"].iter().enumerate() {
            wb.set_input(0, CellRef::new(r as u32 + 1, 1), v);
        }
        wb.set_input(0, c("B5"), "=MAX(B3:B4)");
        assert_eq!(wb.totaux_incomplets(0)[0].oubliees, vec![c("B2")]);
        // Total au-dessus de sa liste : rien.
        let mut wb = depenses();
        wb.set_input(0, c("B6"), "");
        wb.set_input(0, c("B1"), "=SOMME(B3:B4)");
        assert!(wb.totaux_incomplets(0).is_empty());
    }

    #[test]
    fn somme_en_chaine_qui_saute_une_ligne() {
        let mut wb = depenses();
        wb.set_input(0, c("B5"), "50");
        wb.set_input(0, c("B6"), "=B2 + B3+B5");
        let t = wb.totaux_incomplets(0);
        assert_eq!(
            t,
            vec![TotalIncomplet {
                cellule: c("B6"),
                oubliees: vec![c("B4")],
                apres: "=B2 + B3+B4+B5".into(),
                place: PlaceOubli::Milieu,
            }]
        );
        // Avec des `$`, en ligne, une case vide tolérée.
        let mut wb = Workbook::new();
        for (col, v) in ["1", "2", "", "4", "5", "6"].iter().enumerate() {
            wb.set_input(0, CellRef::new(0, col as u32), v);
        }
        wb.set_input(0, c("H1"), "=$A$1+$B$1+$E$1+$F$1");
        let t = wb.totaux_incomplets(0);
        assert_eq!(t[0].oubliees, vec![c("D1")]);
        assert_eq!(t[0].apres, "=$A$1+$B$1+$D$1+$E$1+$F$1");
    }

    #[test]
    fn sommes_en_chaine_voulues_pas_signalees() {
        let cas = [
            // Une ligne sur deux (quantité / prix…).
            "=B2+B4+B6",
            // Seulement deux cases : un choix.
            "=B2+B5",
            // Autre opération, ordre différent, autre colonne, plage.
            "=B2+B3-B5",
            "=B5+B3+B2",
            "=B2+B3+C5",
            "=B2+B3+SOMME(B5:B5)",
            "=-B2+B3+B5",
            // Rien n'est sauté.
            "=B2+B3+B4+B5",
        ];
        for total in cas {
            let mut wb = depenses();
            wb.set_input(0, c("B5"), "50");
            wb.set_input(0, c("B6"), "7");
            wb.set_input(0, c("B7"), total);
            assert!(wb.totaux_incomplets(0).is_empty(), "{total}");
        }
        // Une case sautée qui est un texte ou une formule : voulu.
        for entre in ["Remise", "=B2*2"] {
            let mut wb = depenses();
            wb.set_input(0, c("B4"), entre);
            wb.set_input(0, c("B5"), "50");
            wb.set_input(0, c("B6"), "=B2+B3+B5");
            assert!(wb.totaux_incomplets(0).is_empty(), "{entre}");
        }
    }
}
