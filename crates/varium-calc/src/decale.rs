//! « Le total qui se trompe de ligne » : un total de ligne (`=SOMME(B7:D7)` en E8)
//! qui compte la ligne voisine au lieu de la sienne, alors que les totaux du dessus
//! et du dessous comptent chacun leur propre ligne. Cela arrive après un collage
//! décalé d'une ligne, une ligne insérée au mauvais endroit ou une formule retapée
//! de mémoire : le total « tombe juste » en apparence, mais il additionne les
//! chiffres du voisin.
//!
//! Même chose en ligne : un total de colonne (`=SOMME(B2:B6)` en C7) qui compte la
//! colonne d'à côté, au milieu d'une ligne de totaux qui comptent chacun la leur.
//!
//! Règles prudentes, pour ne jamais crier au loup :
//! - seules les formules dont toutes les références relatives visent **une seule**
//!   ligne (ou colonne), sur la même feuille, sont regardées (un solde cumulé
//!   `=E7+C8` ou une variation `=B8-B7` ne le sont pas) ; les références
//!   entièrement absolues (`$H$1`, un taux) sont permises ;
//! - le décalage attendu est celui de la **majorité** des formules voisines de même
//!   forme, d'un seul tenant dans la colonne (ou la ligne) : au moins deux, et
//!   strictement plus nombreuses que celles qui partagent le décalage suspect (une
//!   colonne « valeur de la ligne précédente » `=B7` en C8, C9… reste juste) ;
//! - la bonne ligne doit contenir quelque chose à compter.

use std::collections::HashMap;

use crate::lexer::{Kind, tokenize};
use crate::refs::CellRef;
use crate::rewrite::shift_formula;
use crate::workbook::Workbook;

/// Nombre maximal de cellules lues pour vérifier que la bonne ligne n'est pas vide.
const MAX_CELLULES_VERIFIEES: u32 = 256;

/// Un total qui compte la ligne (ou la colonne) d'à côté.
#[derive(Debug, Clone, PartialEq)]
pub struct TotalDecale {
    /// La cellule du total.
    pub cellule: CellRef,
    /// Vrai pour un total de ligne (la formule vise une autre ligne) ; faux pour un
    /// total de colonne (elle vise une autre colonne).
    pub en_ligne: bool,
    /// La ligne (ou colonne) comptée aujourd'hui, à partir de 0.
    pub visee: u32,
    /// La ligne (ou colonne) qu'elle devrait compter, comme ses voisines.
    pub bonne: u32,
    /// La formule corrigée.
    pub attendue: String,
}

/// La seule ligne (`en_ligne`) ou colonne visée par les références relatives d'une
/// formule ; `None` si la formule en vise plusieurs, aucune, une autre feuille,
/// une colonne ou une ligne entière, ou une référence à moitié absolue sur cet axe.
fn axe_unique(saisie: &str, en_ligne: bool) -> Option<u32> {
    if !saisie.starts_with('=') {
        return None;
    }
    let mut axe = None;
    for t in tokenize(saisie) {
        let Kind::Ref(r) = &t.kind else {
            continue;
        };
        if r.sheet.is_some() {
            return None;
        }
        for a in [Some(r.start), r.end].into_iter().flatten() {
            if a.all_rows || a.all_cols {
                return None;
            }
            if a.abs_row && a.abs_col {
                // Une constante (taux, plafond…) : elle ne dit rien de la ligne.
                continue;
            }
            let (v, abs) = if en_ligne {
                (a.row, a.abs_row)
            } else {
                (a.col, a.abs_col)
            };
            if abs {
                return None;
            }
            match axe {
                None => axe = Some(v),
                Some(x) if x == v => {}
                Some(_) => return None,
            }
        }
    }
    axe
}

/// Décale une formule le long de l'axe (lignes si `en_ligne`, sinon colonnes).
fn decaler(saisie: &str, de: i64, en_ligne: bool) -> String {
    let de = de.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    if en_ligne {
        shift_formula(saisie, de, 0)
    } else {
        shift_formula(saisie, 0, de)
    }
}

/// Une formule regardée : position le long de la suite, décalage entre la ligne
/// visée et la sienne, et forme ramenée sur la ligne 1 (ou la colonne A).
struct Entree<'a> {
    pos: u32,
    saisie: &'a str,
    ecart: i64,
    forme: String,
}

impl Workbook {
    /// Les totaux de la feuille qui comptent la ligne (ou la colonne) d'à côté au
    /// lieu de la leur, triés par position.
    pub fn totaux_decales(&self, feuille: usize) -> Vec<TotalDecale> {
        let Some(f) = self.sheets.get(feuille) else {
            return Vec::new();
        };
        let mut sortie = Vec::new();
        for en_ligne in [true, false] {
            // Suites : pour un total de ligne, les cellules d'une même colonne ;
            // pour un total de colonne, celles d'une même ligne.
            let mut suites: HashMap<u32, Vec<Entree>> = HashMap::new();
            for (at, cell) in f.cells() {
                let Some(axe) = axe_unique(&cell.input, en_ligne) else {
                    continue;
                };
                let (pos, suite) = if en_ligne {
                    (at.row, at.col)
                } else {
                    (at.col, at.row)
                };
                let forme = decaler(&cell.input, -i64::from(axe), en_ligne);
                if forme.contains("#REF!") {
                    continue;
                }
                suites.entry(suite).or_default().push(Entree {
                    pos,
                    saisie: &cell.input,
                    ecart: i64::from(axe) - i64::from(pos),
                    forme,
                });
            }
            for (suite, mut entrees) in suites {
                entrees.sort_unstable_by_key(|e| e.pos);
                // Morceaux d'un seul tenant.
                let mut debut = 0;
                for i in 1..=entrees.len() {
                    if i == entrees.len() || entrees[i].pos != entrees[i - 1].pos + 1 {
                        self.decales_du_morceau(
                            feuille,
                            suite,
                            &entrees[debut..i],
                            en_ligne,
                            &mut sortie,
                        );
                        debut = i;
                    }
                }
            }
        }
        sortie.sort_by_key(|t: &TotalDecale| (t.cellule, !t.en_ligne));
        sortie.dedup_by_key(|t| t.cellule);
        sortie
    }

    fn decales_du_morceau(
        &self,
        feuille: usize,
        suite: u32,
        morceau: &[Entree],
        en_ligne: bool,
        sortie: &mut Vec<TotalDecale>,
    ) {
        if morceau.len() < 3 {
            return;
        }
        let mut comptes: HashMap<(i64, &str), usize> = HashMap::new();
        for e in morceau {
            *comptes.entry((e.ecart, e.forme.as_str())).or_default() += 1;
        }
        for e in morceau {
            let mien = comptes[&(e.ecart, e.forme.as_str())];
            // Le décalage le plus suivi parmi les formules de même forme.
            let Some((ecart, nombre)) = comptes
                .iter()
                .filter(|((ecart, forme), _)| *forme == e.forme && *ecart != e.ecart)
                .map(|((ecart, _), n)| (*ecart, *n))
                .max_by_key(|&(ecart, n)| (n, std::cmp::Reverse(ecart.abs())))
            else {
                continue;
            };
            if nombre < 2 || nombre <= mien {
                continue;
            }
            let bonne = i64::from(e.pos) + ecart;
            let Ok(bonne) = u32::try_from(bonne) else {
                continue;
            };
            let attendue = decaler(&e.forme, i64::from(bonne), en_ligne);
            if attendue.contains("#REF!") || attendue == e.saisie {
                continue;
            }
            if !self.axe_rempli(feuille, &attendue, bonne, en_ligne) {
                continue;
            }
            let visee = u32::try_from(i64::from(e.pos) + e.ecart).unwrap_or(0);
            let cellule = if en_ligne {
                CellRef::new(e.pos, suite)
            } else {
                CellRef::new(suite, e.pos)
            };
            sortie.push(TotalDecale {
                cellule,
                en_ligne,
                visee,
                bonne,
                attendue,
            });
        }
    }

    /// Vrai si une des cellules visées par la formule corrigée, sur la bonne ligne
    /// (ou colonne), est remplie.
    fn axe_rempli(&self, feuille: usize, formule: &str, axe: u32, en_ligne: bool) -> bool {
        let mut lues = 0;
        for t in tokenize(formule) {
            let Kind::Ref(r) = &t.kind else {
                continue;
            };
            let fin = r.end.unwrap_or(r.start);
            let (a, b) = if en_ligne {
                (r.start.col.min(fin.col), r.start.col.max(fin.col))
            } else {
                (r.start.row.min(fin.row), r.start.row.max(fin.row))
            };
            for v in a..=b {
                lues += 1;
                if lues > MAX_CELLULES_VERIFIEES {
                    return false;
                }
                let at = if en_ligne {
                    CellRef::new(axe, v)
                } else {
                    CellRef::new(v, axe)
                };
                if !self.input(feuille, at).trim().is_empty() {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classeur(lignes: &[&[&str]]) -> Workbook {
        let mut wb = Workbook::new();
        for (r, ligne) in lignes.iter().enumerate() {
            for (c, saisie) in ligne.iter().enumerate() {
                wb.set_input(0, CellRef::new(r as u32, c as u32), saisie);
            }
        }
        wb
    }

    #[test]
    fn axe_unique_des_formules() {
        assert_eq!(axe_unique("=SOMME(B7:D7)", true), Some(6));
        assert_eq!(axe_unique("=B7*$H$1", true), Some(6));
        assert_eq!(axe_unique("=E7+C8", true), None);
        assert_eq!(axe_unique("=SOMME(B2:B6)", true), None);
        assert_eq!(axe_unique("=SOMME(B2:B6)", false), Some(1));
        assert_eq!(axe_unique("=B$7*2", true), None);
        assert_eq!(axe_unique("=SOMME(A:A)", false), None);
        assert_eq!(axe_unique("=Feuil2!B7", true), None);
        assert_eq!(axe_unique("=1+2", true), None);
        assert_eq!(axe_unique("texte", true), None);
    }

    #[test]
    fn total_de_ligne_qui_compte_la_ligne_du_dessus() {
        let wb = classeur(&[
            &["Mois", "Loyer", "Courses", "Total"],
            &["Janvier", "700", "300", "=SOMME(B2:C2)"],
            &["Février", "700", "280", "=SOMME(B2:C2)"],
            &["Mars", "700", "310", "=SOMME(B4:C4)"],
            &["Avril", "700", "290", "=SOMME(B5:C5)"],
        ]);
        assert_eq!(
            wb.totaux_decales(0),
            vec![TotalDecale {
                cellule: CellRef::new(2, 3),
                en_ligne: true,
                visee: 1,
                bonne: 2,
                attendue: "=SOMME(B3:C3)".into(),
            }]
        );
    }

    #[test]
    fn decalage_en_fin_de_liste_avec_un_seul_voisin_de_chaque_forme() {
        // Le dernier total compte une ligne vide sous la liste : pas de voisin
        // dessous, la relecture « formule incohérente » ne le verrait pas.
        let wb = classeur(&[
            &["A", "1", "2", "=B1+C1"],
            &["B", "3", "4", "=B2+C2"],
            &["C", "5", "6", "=B3+C3"],
            &["D", "7", "8", "=B3+C3"],
        ]);
        let t = wb.totaux_decales(0);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].cellule, CellRef::new(3, 3));
        assert_eq!(t[0].attendue, "=B4+C4");
    }

    #[test]
    fn deux_lignes_echangees() {
        let wb = classeur(&[
            &["1", "=A1*2"],
            &["2", "=A3*2"],
            &["3", "=A2*2"],
            &["4", "=A4*2"],
            &["5", "=A5*2"],
        ]);
        let t = wb.totaux_decales(0);
        let cellules: Vec<CellRef> = t.iter().map(|t| t.cellule).collect();
        assert_eq!(cellules, vec![CellRef::new(1, 1), CellRef::new(2, 1)]);
        assert_eq!(t[0].attendue, "=A2*2");
        assert_eq!(t[1].attendue, "=A3*2");
    }

    #[test]
    fn une_colonne_valeur_precedente_reste_juste() {
        // Toutes les formules visent la ligne du dessus : c'est voulu.
        let wb = classeur(&[&["10", ""], &["12", "=A1"], &["15", "=A2"], &["11", "=A3"]]);
        assert!(wb.totaux_decales(0).is_empty());
    }

    #[test]
    fn pas_de_majorite_pas_de_remarque() {
        // Deux formes à égalité (2 contre 2) : on ne sait pas laquelle est juste.
        let wb = classeur(&[&["1", "=A1"], &["2", "=A2"], &["3", "=A2"], &["4", "=A3"]]);
        assert!(wb.totaux_decales(0).is_empty());
    }

    #[test]
    fn la_bonne_ligne_doit_avoir_des_valeurs() {
        let wb = classeur(&[
            &["1", "2", "=A1+B1"],
            &["3", "4", "=A2+B2"],
            &["5", "6", "=A3+B3"],
            &["", "", "=A3+B3"],
        ]);
        assert!(wb.totaux_decales(0).is_empty());
    }

    #[test]
    fn total_de_colonne_qui_compte_la_colonne_d_a_cote() {
        let wb = classeur(&[
            &["1", "2", "3", "4"],
            &["5", "6", "7", "8"],
            &[
                "=SOMME(A1:A2)",
                "=SOMME(B1:B2)",
                "=SOMME(B1:B2)",
                "=SOMME(D1:D2)",
            ],
        ]);
        assert_eq!(
            wb.totaux_decales(0),
            vec![TotalDecale {
                cellule: CellRef::new(2, 2),
                en_ligne: false,
                visee: 1,
                bonne: 2,
                attendue: "=SOMME(C1:C2)".into(),
            }]
        );
    }

    #[test]
    fn feuille_inconnue_ou_vide() {
        assert!(Workbook::new().totaux_decales(0).is_empty());
        assert!(Workbook::new().totaux_decales(7).is_empty());
    }

    #[test]
    fn les_formules_tres_loin_ne_paniquent_pas() {
        let mut wb = Workbook::new();
        let fin = crate::refs::MAX_ROWS - 1;
        for i in 0..3 {
            let l = fin - i;
            wb.set_input(0, CellRef::new(l, 0), "1");
            wb.set_input(0, CellRef::new(l, 1), &format!("=A{}", l + 1));
        }
        wb.set_input(0, CellRef::new(fin - 3, 1), &format!("=A{}", fin + 1));
        let _ = wb.totaux_decales(0);
    }

    #[test]
    fn aucun_modele_ni_exemple_n_est_signale() {
        for t in crate::templates::templates() {
            for lang in varium_core::Lang::ALL {
                let wb = Workbook::from_template(t.id, lang).expect("modèle");
                for f in 0..wb.sheets.len() {
                    assert!(wb.totaux_decales(f).is_empty(), "{} ({lang:?})", t.id);
                }
            }
        }
        let wb = Workbook::sample();
        for f in 0..wb.sheets.len() {
            assert!(wb.totaux_decales(f).is_empty());
        }
    }
}
