//! « Garde-fou deviné » : Varium propose tout seul les garde-fous évidents d'un
//! classeur, à épingler d'un clic (voir [`crate::garde`]).
//!
//! Trois cas, reconnus par des règles prudentes et dans les six langues de
//! l'interface :
//! - un **solde** (ou un « reste », un « disponible »…) calculé par une formule et
//!   positif aujourd'hui → « jamais négatif » ;
//! - des **parts** qui font 100 % : une formule qui additionne au moins deux
//!   cellules en pourcentage et vaut 100 % (ou 100 sous un intitulé « % ») →
//!   « toujours égal à 100 % » ;
//! - un **plafond** : un intitulé « Plafond », « Limite », « Maximum »… à côté
//!   d'un nombre tapé, et tout près un total (une formule qui lit au moins deux
//!   cellules, sans lire le plafond lui-même) qui ne le dépasse pas → « au plus ».
//!
//! On ne propose que des règles **respectées en ce moment** (un garde-fou déjà
//! franchi n'aurait rien de « deviné »), jamais sur une cellule déjà gardée, et
//! au plus [`MAX_DEVINES`] suggestions.

use std::collections::HashSet;

use crate::eval::is_formula;
use crate::format::NumberFormat;
use crate::garde::{GardeFou, RegleGarde};
use crate::parser::{collect_refs, parse};
use crate::refs::{CellRef, Range};
use crate::value::Value;
use crate::workbook::Workbook;

/// Nombre maximal de suggestions rendues.
pub const MAX_DEVINES: usize = 50;

/// Au-delà de ce nombre de formules dans une feuille, on ne la parcourt pas
/// (la suggestion doit rester instantanée).
const MAX_FORMULES: usize = 20_000;

/// Distance (en lignes et en colonnes) entre un plafond et son total.
const PORTEE_PLAFOND: u32 = 3;

/// Mots d'un intitulé de solde, dans les six langues (en minuscules, sans le
/// « s » du pluriel).
const MOTS_SOLDE: &[&str] = &[
    // fr
    "solde",
    "reste",
    "restant",
    "disponible",
    "trésorerie",
    // en
    "balance",
    "remaining",
    "leftover",
    // es, pt, it
    "saldo",
    "resto",
    "restante",
    "disponibile",
    "rimanente",
    "disponível",
    // de
    "kontostand",
    "guthaben",
    "rest",
    "restbetrag",
    "verbleibend",
];

/// Mots d'un intitulé de plafond.
const MOTS_PLAFOND: &[&str] = &[
    "plafond",
    "limite",
    "maximum",
    "max",
    "enveloppe",
    "cap",
    "ceiling",
    "limit",
    "tope",
    "límite",
    "máximo",
    "massimo",
    "tetto",
    "teto",
    "obergrenze",
    "höchstbetrag",
    "höchstens",
];

/// Mots d'un intitulé de parts (avec le signe « % »).
const MOTS_PARTS: &[&str] = &[
    "%",
    "part",
    "pourcentage",
    "répartition",
    "share",
    "percent",
    "percentage",
    "porcentaje",
    "reparto",
    "percentuale",
    "quota",
    "anteil",
    "prozent",
    "percentagem",
];

/// Une formule de la feuille : sa cellule, sa valeur et les plages qu'elle lit.
type Formule = (CellRef, f64, Vec<(usize, Range)>);

/// Pourquoi Varium propose ce garde-fou.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaisonGarde {
    /// Un solde (reste, disponible…) positif aujourd'hui.
    Solde,
    /// Des parts qui font 100 %.
    Parts,
    /// Un total plafonné par la cellule indiquée (le nombre tapé près de
    /// l'intitulé « Plafond »).
    Plafond { plafond: CellRef },
}

/// Un garde-fou proposé.
#[derive(Clone, Debug, PartialEq)]
pub struct GardeSuggere {
    pub feuille: usize,
    pub garde: GardeFou,
    pub raison: RaisonGarde,
    /// Libellé lisible de la cellule (« Solde · Décembre »), s'il y en a.
    pub libelle: Option<String>,
}

/// Les mots d'un intitulé : minuscules, découpés sur tout ce qui n'est ni lettre
/// ni chiffre (le « % » reste un mot), sans le « s » final du pluriel.
fn mots(t: &str) -> Vec<String> {
    let bas = t.to_lowercase();
    let mut out = Vec::new();
    let mut mot = String::new();
    let pousser = |mot: &mut String, out: &mut Vec<String>| {
        if !mot.is_empty() {
            let m = std::mem::take(mot);
            let m = match m.strip_suffix('s') {
                Some(sans) if sans.chars().count() >= 3 => sans.to_string(),
                _ => m,
            };
            out.push(m);
        }
    };
    for ch in bas.chars() {
        if ch.is_alphanumeric() {
            mot.push(ch);
        } else {
            pousser(&mut mot, &mut out);
            if ch == '%' {
                out.push("%".into());
            }
        }
    }
    pousser(&mut mot, &mut out);
    out
}

fn contient(t: &str, liste: &[&str]) -> bool {
    mots(t).iter().any(|m| liste.contains(&m.as_str()))
}

fn est_pourcentage(n: &NumberFormat) -> bool {
    matches!(n, NumberFormat::Percent(_))
}

impl Workbook {
    /// Les garde-fous évidents que Varium propose d'épingler (voir le module).
    pub fn gardes_devines(&self) -> Vec<GardeSuggere> {
        let noms = crate::eval::sheet_resolver(&self.sheets);
        let resoudre = |n: &str| noms.get(&n.to_lowercase()).copied();
        let mut out: Vec<GardeSuggere> = Vec::new();
        let mut prises: HashSet<(usize, CellRef)> = HashSet::new();
        for (s, feuille) in self.sheets.iter().enumerate() {
            // Les formules de la feuille, avec les plages qu'elles lisent.
            let mut formules: Vec<Formule> = Vec::new();
            for (r, cell) in &feuille.cells {
                if !is_formula(&cell.input) || self.garde(s, *r).is_some() {
                    continue;
                }
                if formules.len() >= MAX_FORMULES {
                    formules.clear();
                    break;
                }
                let Value::Number(v) = self.value(s, *r) else {
                    continue;
                };
                if !v.is_finite() {
                    continue;
                }
                let Ok(expr) = parse(&cell.input, s, &resoudre) else {
                    continue;
                };
                let mut plages = Vec::new();
                collect_refs(&expr, &mut plages);
                if !plages.is_empty() {
                    formules.push((*r, v, plages));
                }
            }
            let cellules_lues =
                |plages: &[(usize, Range)]| -> u64 { plages.iter().map(|(_, p)| p.area()).sum() };
            let proposer = |out: &mut Vec<GardeSuggere>,
                            prises: &mut HashSet<(usize, CellRef)>,
                            cellule,
                            regle,
                            raison| {
                if out.len() < MAX_DEVINES && prises.insert((s, cellule)) {
                    out.push(GardeSuggere {
                        feuille: s,
                        garde: GardeFou {
                            cellule,
                            regle,
                            note: String::new(),
                        },
                        raison,
                        libelle: self.libelle(s, cellule),
                    });
                }
            };

            // 1. Les parts qui font 100 %.
            for (r, v, plages) in &formules {
                if cellules_lues(plages) < 2 {
                    continue;
                }
                let en_pourcentage = est_pourcentage(&self.format(s, *r).number) || {
                    let mut lues = plages
                        .iter()
                        .filter(|(ps, p)| *ps < self.sheets.len() && p.area() <= 10_000)
                        .flat_map(|(ps, p)| p.iter().map(move |c| (*ps, c)))
                        .filter(|&(ps, c)| !self.input(ps, c).trim().is_empty())
                        .peekable();
                    lues.peek().is_some()
                        && lues.all(|(ps, c)| est_pourcentage(&self.format(ps, c).number))
                };
                let tol = 1e-9;
                let regle = if en_pourcentage && (v - 1.0).abs() <= tol {
                    Some(1.0)
                } else if (v - 100.0).abs() <= 100.0 * tol
                    && self
                        .libelle(s, *r)
                        .is_some_and(|l| contient(&l, MOTS_PARTS))
                {
                    Some(100.0)
                } else {
                    None
                };
                if let Some(valeur) = regle {
                    proposer(
                        &mut out,
                        &mut prises,
                        *r,
                        RegleGarde::Egal { valeur },
                        RaisonGarde::Parts,
                    );
                }
            }

            // 2. Les plafonds : intitulé, puis le nombre tapé juste à droite ou dessous.
            for (l, cell) in &feuille.cells {
                if is_formula(&cell.input) {
                    continue;
                }
                let Value::Text(t) = self.value(s, *l) else {
                    continue;
                };
                if t.chars().count() > 40 || !contient(&t, MOTS_PLAFOND) {
                    continue;
                }
                let voisins = [
                    l.col.checked_add(1).map(|c| CellRef::new(l.row, c)),
                    l.row.checked_add(1).map(|r| CellRef::new(r, l.col)),
                ];
                let Some((plafond, max)) = voisins.into_iter().flatten().find_map(|c| {
                    let input = self.input(s, c);
                    if input.trim().is_empty() || is_formula(input) {
                        return None;
                    }
                    match self.value(s, c) {
                        Value::Number(n) if n.is_finite() && n > 0.0 => Some((c, n)),
                        _ => None,
                    }
                }) else {
                    continue;
                };
                let proche = |c: &CellRef| {
                    c.row.abs_diff(plafond.row) <= PORTEE_PLAFOND
                        && c.col.abs_diff(plafond.col) <= PORTEE_PLAFOND
                };
                let total = formules
                    .iter()
                    .filter(|(r, v, plages)| {
                        proche(r)
                            && (0.0..=max * (1.0 + 1e-9)).contains(v)
                            && cellules_lues(plages) >= 2
                            && !plages.iter().any(|(ps, p)| *ps == s && p.contains(plafond))
                            && !prises.contains(&(s, *r))
                            // Un solde n'est pas un total plafonné.
                            && !self
                                .libelle(s, *r)
                                .is_some_and(|l| contient(&l, MOTS_SOLDE))
                    })
                    .min_by_key(|(r, _, _)| {
                        (
                            r.row.abs_diff(plafond.row) + r.col.abs_diff(plafond.col),
                            *r,
                        )
                    });
                if let Some((r, _, _)) = total {
                    proposer(
                        &mut out,
                        &mut prises,
                        *r,
                        RegleGarde::Maximum { valeur: max },
                        RaisonGarde::Plafond { plafond },
                    );
                }
            }

            // 3. Les soldes positifs.
            for (r, v, _) in &formules {
                if *v < 0.0 {
                    continue;
                }
                if self
                    .libelle(s, *r)
                    .is_some_and(|l| contient(&l, MOTS_SOLDE))
                {
                    proposer(
                        &mut out,
                        &mut prises,
                        *r,
                        RegleGarde::Positif,
                        RaisonGarde::Solde,
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    #[test]
    fn decoupage_des_mots() {
        assert_eq!(mots("Reste à vivre"), ["reste", "à", "vivre"]);
        assert_eq!(mots("Soldes (€)"), ["solde"]);
        assert_eq!(mots("Part (%)"), ["part", "%"]);
        assert!(contient("Plafond mensuel", MOTS_PLAFOND));
        assert!(!contient("Maximilien", MOTS_PLAFOND));
        assert!(contient("Kontostand", MOTS_SOLDE));
        assert!(!contient("Restaurant", MOTS_SOLDE));
    }

    /// Un budget : recettes, dépenses, solde, et un plafond de dépenses.
    fn budget() -> Workbook {
        let mut wb = Workbook::new();
        for (a, b) in [
            ("A1", "Salaire"),
            ("B1", "2000"),
            ("A2", "Loyer"),
            ("B2", "700"),
            ("A3", "Courses"),
            ("B3", "400"),
            ("A4", "Total dépenses"),
            ("B4", "=SOMME(B2:B3)"),
            ("A5", "Solde"),
            ("B5", "=B1-B4"),
            ("D3", "Plafond"),
            ("E3", "1500"),
        ] {
            wb.set_input(0, c(a), b);
        }
        wb
    }

    #[test]
    fn solde_et_plafond() {
        let wb = budget();
        let s = wb.gardes_devines();
        assert_eq!(s.len(), 2, "{s:?}");
        let plafond = s.iter().find(|g| g.garde.cellule == c("B4")).unwrap();
        assert_eq!(plafond.garde.regle, RegleGarde::Maximum { valeur: 1500.0 });
        assert_eq!(plafond.raison, RaisonGarde::Plafond { plafond: c("E3") });
        let solde = s.iter().find(|g| g.garde.cellule == c("B5")).unwrap();
        assert_eq!(solde.garde.regle, RegleGarde::Positif);
        assert_eq!(solde.raison, RaisonGarde::Solde);
        assert_eq!(solde.libelle.as_deref(), Some("Solde"));
    }

    #[test]
    fn rien_de_franchi_ni_de_deja_garde() {
        let mut wb = budget();
        // Un solde déjà négatif et un total au-dessus du plafond : rien à deviner.
        wb.set_input(0, c("B2"), "1900");
        assert!(wb.gardes_devines().is_empty());
        // Une cellule déjà gardée n'est plus proposée.
        let mut wb = budget();
        wb.poser_garde(
            0,
            GardeFou {
                cellule: c("B5"),
                regle: RegleGarde::Minimum { valeur: 100.0 },
                note: String::new(),
            },
        );
        let s = wb.gardes_devines();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].garde.cellule, c("B4"));
    }

    #[test]
    fn le_total_qui_lit_le_plafond_n_est_pas_plafonne() {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "Plafond");
        wb.set_input(0, c("B1"), "500");
        wb.set_input(0, c("A2"), "Dépensé");
        wb.set_input(0, c("B2"), "120");
        wb.set_input(0, c("A3"), "Reste");
        wb.set_input(0, c("B3"), "=B1-B2");
        let s = wb.gardes_devines();
        // B3 lit le plafond : c'est un reste (jamais négatif), pas un total plafonné.
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].garde.cellule, c("B3"));
        assert_eq!(s[0].garde.regle, RegleGarde::Positif);
    }

    #[test]
    fn parts_a_cent_pour_cent() {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "50 %");
        wb.set_input(0, c("A2"), "30 %");
        wb.set_input(0, c("A3"), "20 %");
        wb.set_input(0, c("A4"), "=SOMME(A1:A3)");
        // Des parts en nombres simples, sous un intitulé « Part (%) ».
        wb.set_input(0, c("C1"), "Part (%)");
        wb.set_input(0, c("C2"), "60");
        wb.set_input(0, c("C3"), "40");
        wb.set_input(0, c("C4"), "=SUM(C2:C3)");
        // Une somme qui vaut 100 sans rien de « % » : pas une part.
        wb.set_input(0, c("E1"), "Pommes");
        wb.set_input(0, c("E2"), "60");
        wb.set_input(0, c("E3"), "40");
        wb.set_input(0, c("E4"), "=SOMME(E2:E3)");
        let s = wb.gardes_devines();
        assert_eq!(s.len(), 2, "{s:?}");
        assert_eq!(s[0].garde.cellule, c("A4"));
        assert_eq!(s[0].garde.regle, RegleGarde::Egal { valeur: 1.0 });
        assert_eq!(s[0].raison, RaisonGarde::Parts);
        assert_eq!(s[1].garde.cellule, c("C4"));
        assert_eq!(s[1].garde.regle, RegleGarde::Egal { valeur: 100.0 });
        // Une fois épinglées, elles sont respectées et ne sont plus proposées.
        for g in &s {
            assert!(wb.poser_garde(g.feuille, g.garde.clone()));
        }
        assert!(wb.gardes_franchis().is_empty());
        assert!(wb.gardes_devines().is_empty());
    }

    #[test]
    fn langues_et_autres_feuilles() {
        let mut wb = Workbook::new();
        let f = wb.add_sheet();
        wb.set_input(f, c("A1"), "Income");
        wb.set_input(f, c("B1"), "10");
        wb.set_input(f, c("A2"), "Balance");
        wb.set_input(f, c("B2"), "=B1*2");
        wb.set_input(0, c("A1"), "Kontostand");
        wb.set_input(0, c("B1"), "='Feuille 2'!B2+1");
        let s = wb.gardes_devines();
        assert_eq!(s.len(), 2, "{s:?}");
        assert_eq!((s[0].feuille, s[0].garde.cellule), (0, c("B1")));
        assert_eq!((s[1].feuille, s[1].garde.cellule), (f, c("B2")));
        assert!(s.iter().all(|g| g.garde.regle == RegleGarde::Positif));
    }

    #[test]
    fn une_feuille_vide_ou_sans_formule() {
        assert!(Workbook::new().gardes_devines().is_empty());
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "Solde");
        wb.set_input(0, c("B1"), "300");
        // Un solde tapé à la main n'est pas calculé : rien à garder.
        assert!(wb.gardes_devines().is_empty());
    }
}
