//! « Qui dépend de moi ? » : ce qu'une modification ferait bouger, avant de la faire.
//!
//! [`Workbook::dependants`] descend, de formule en formule et de feuille en feuille,
//! toutes les cellules qui utilisent une cellule donnée (l'audit des dépendants de
//! LibreOffice, mais jusqu'au bout de la chaîne). [`Workbook::impact`] simule ensuite
//! une nouvelle saisie sur une copie du classeur et rend, pour chacune, l'ancienne et
//! la nouvelle valeur : « ce changement modifiera 3 totaux, dont Solde · Décembre :
//! 1 480 € → 1 250 € ». Le classeur lui-même n'est jamais modifié.
//!
//! Les **totaux** sont les dépendants que plus aucune formule n'utilise : les
//! résultats au bout de la chaîne, ceux qu'on regarde. Comme pour « Pourquoi cette
//! valeur a changé ? », seules les références écrites dans les formules sont suivies
//! (pas `INDIRECT` ni `DECALER`).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::eval::is_formula;
use crate::parser::{collect_refs, parse};
use crate::refs::{CellRef, Range};
use crate::value::Value;
use crate::workbook::Workbook;

/// Nombre maximal de dépendants suivis : au-delà, le résultat est marqué tronqué
/// plutôt que de figer l'interface.
pub const MAX_DEPENDANTS: usize = 20_000;

/// Au-delà de cette surface, une plage n'est pas dépliée case par case dans l'index
/// (une colonne entière compte plus d'un million de cases) : elle est testée à part.
const GRANDE_PLAGE: u64 = 4_096;

/// Distance maximale parcourue pour trouver le libellé d'une ligne ou d'une colonne.
const PORTEE_LIBELLE: u32 = 256;

/// Une cellule qui dépend (directement ou non) de la cellule étudiée.
#[derive(Debug, Clone, PartialEq)]
pub struct Dependant {
    pub feuille: usize,
    pub cellule: CellRef,
    /// Valeur actuelle, et valeur après la modification simulée (égale à `avant`
    /// quand on ne simule rien).
    pub avant: Value,
    pub apres: Value,
    /// Plus aucune formule ne l'utilise : c'est un résultat au bout de la chaîne.
    pub total: bool,
    /// Nombre de formules traversées depuis la cellule étudiée (1 = l'utilise directement).
    pub distance: usize,
    /// Libellé lisible tiré des en-têtes de la ligne et de la colonne (« Solde ·
    /// Décembre »), s'il y en a.
    pub libelle: Option<String>,
}

impl Dependant {
    /// La valeur bougerait-elle ?
    pub fn change(&self) -> bool {
        self.avant != self.apres
    }

    /// Écart numérique (après − avant) quand les deux valeurs sont des nombres
    /// (une cellule vide compte pour zéro).
    pub fn ecart(&self) -> Option<f64> {
        let n = |v: &Value| match v {
            Value::Number(n) => Some(*n),
            Value::Empty => Some(0.0),
            _ => None,
        };
        if self.avant.is_empty() && self.apres.is_empty() {
            return None;
        }
        Some(n(&self.apres)? - n(&self.avant)?)
    }
}

/// La réponse à « Qui dépend de moi ? ».
#[derive(Debug, Clone, PartialEq)]
pub struct Impact {
    pub feuille: usize,
    pub cellule: CellRef,
    /// Saisie actuelle de la cellule, et saisie simulée.
    pub saisie_avant: String,
    pub saisie_apres: String,
    /// Tous les dépendants, totaux d'abord, puis par feuille, ligne et colonne.
    pub dependants: Vec<Dependant>,
    /// Le parcours a été coupé (classeur immense).
    pub tronque: bool,
}

impl Impact {
    /// Les totaux (résultats au bout de la chaîne).
    pub fn totaux(&self) -> impl Iterator<Item = &Dependant> + '_ {
        self.dependants.iter().filter(|d| d.total)
    }

    /// Nombre de dépendants dont la valeur bougerait.
    pub fn modifies(&self) -> usize {
        self.dependants.iter().filter(|d| d.change()).count()
    }

    /// Nombre de totaux dont la valeur bougerait.
    pub fn totaux_modifies(&self) -> usize {
        self.totaux().filter(|d| d.change()).count()
    }

    /// Le total qui bougerait le plus (le plus grand écart, sinon le premier qui
    /// change) : celui qu'on cite dans le résumé.
    pub fn principal(&self) -> Option<&Dependant> {
        let mut meilleur: Option<&Dependant> = None;
        for d in self.totaux().filter(|d| d.change()) {
            let poids = |d: &Dependant| d.ecart().map_or(-1.0, f64::abs);
            if meilleur.is_none_or(|m| poids(d) > poids(m)) {
                meilleur = Some(d);
            }
        }
        meilleur
    }

    /// Une simulation a-t-elle été faite (saisie différente de l'actuelle) ?
    pub fn simule(&self) -> bool {
        self.saisie_avant != self.saisie_apres
    }
}

/// Les formules du classeur, indexées par les cellules qu'elles lisent.
struct Index {
    /// (feuille, cellule lue) → formules qui la lisent.
    petites: HashMap<(usize, CellRef), Vec<(usize, CellRef)>>,
    /// Grandes plages, testées une à une : (feuille de la plage, plage, formule).
    grandes: Vec<(usize, Range, (usize, CellRef))>,
}

impl Index {
    fn construire(wb: &Workbook) -> Self {
        let noms = crate::eval::sheet_resolver(&wb.sheets);
        let resoudre = |n: &str| noms.get(&n.to_lowercase()).copied();
        let mut petites: HashMap<(usize, CellRef), Vec<(usize, CellRef)>> = HashMap::new();
        let mut grandes = Vec::new();
        let mut plages: Vec<(usize, Range)> = Vec::new();
        for (s, feuille) in wb.sheets.iter().enumerate() {
            for (r, cell) in &feuille.cells {
                if !is_formula(&cell.input) {
                    continue;
                }
                let Ok(expr) = parse(&cell.input, s, &resoudre) else {
                    continue;
                };
                plages.clear();
                collect_refs(&expr, &mut plages);
                for &(ps, plage) in &plages {
                    if ps >= wb.sheets.len() {
                        continue;
                    }
                    if plage.area() <= GRANDE_PLAGE {
                        for lue in plage.iter() {
                            let liste = petites.entry((ps, lue)).or_default();
                            if !liste.contains(&(s, *r)) {
                                liste.push((s, *r));
                            }
                        }
                    } else {
                        grandes.push((ps, plage, (s, *r)));
                    }
                }
            }
        }
        Index { petites, grandes }
    }

    /// Les formules qui lisent `(feuille, cellule)`.
    fn lecteurs(&self, feuille: usize, cellule: CellRef, out: &mut Vec<(usize, CellRef)>) {
        out.clear();
        if let Some(l) = self.petites.get(&(feuille, cellule)) {
            out.extend_from_slice(l);
        }
        for (ps, plage, f) in &self.grandes {
            if *ps == feuille && plage.contains(cellule) && !out.contains(f) {
                out.push(*f);
            }
        }
    }
}

impl Workbook {
    /// Toutes les cellules qui dépendent de `cellule` (de la feuille `feuille`),
    /// directement ou par l'intermédiaire d'autres formules, avec leur distance et
    /// l'indication « total » (plus aucune formule ne les utilise). La cellule
    /// elle-même n'en fait pas partie, même dans une référence circulaire. Rend aussi
    /// `true` si le parcours a été coupé.
    fn chaine_dependants(
        &self,
        feuille: usize,
        cellule: CellRef,
    ) -> (Vec<(usize, CellRef, usize, bool)>, bool) {
        if feuille >= self.sheets.len() {
            return (Vec::new(), false);
        }
        let index = Index::construire(self);
        let mut tronque = false;
        let mut vues: HashSet<(usize, CellRef)> = HashSet::from([(feuille, cellule)]);
        let mut file: VecDeque<(usize, CellRef, usize)> = VecDeque::from([(feuille, cellule, 0)]);
        let mut trouves: Vec<(usize, CellRef, usize, bool)> = Vec::new();
        let mut lecteurs = Vec::new();
        while let Some((s, c, distance)) = file.pop_front() {
            index.lecteurs(s, c, &mut lecteurs);
            if distance > 0 {
                // Un total : aucune formule (autre qu'elle-même) ne le lit.
                let total = lecteurs.iter().all(|&l| l == (s, c));
                trouves.push((s, c, distance, total));
            }
            for &l in &lecteurs {
                if vues.len() >= MAX_DEPENDANTS {
                    tronque = true;
                    break;
                }
                if vues.insert(l) {
                    file.push_back((l.0, l.1, distance + 1));
                }
            }
        }
        (trouves, tronque)
    }

    /// Les dépendants de `cellule`, sans simulation (avant = après = valeur actuelle).
    pub fn dependants(&self, feuille: usize, cellule: CellRef) -> Impact {
        let saisie = self.input(feuille, cellule).to_string();
        self.impact(feuille, cellule, &saisie)
    }

    /// « Qui dépend de moi ? » : ce que deviendraient les dépendants de `cellule` si
    /// l'on y tapait `nouvelle` (`""` = effacer). Le calcul se fait sur une copie :
    /// le classeur n'est pas modifié. Une feuille hors limites donne un impact vide.
    pub fn impact(&self, feuille: usize, cellule: CellRef, nouvelle: &str) -> Impact {
        let saisie_avant = self.input(feuille, cellule).to_string();
        let (chaine, tronque) = self.chaine_dependants(feuille, cellule);
        let mut impact = Impact {
            feuille,
            cellule,
            saisie_avant: saisie_avant.clone(),
            saisie_apres: nouvelle.to_string(),
            dependants: Vec::with_capacity(chaine.len()),
            tronque,
        };
        if chaine.is_empty() && feuille >= self.sheets.len() {
            impact.saisie_apres = saisie_avant;
            return impact;
        }
        // La saisie sera normalisée comme par `set_input` : on compare sur la copie.
        let copie = if nouvelle != saisie_avant && !chaine.is_empty() {
            let mut copie = self.clone();
            copie.set_input(feuille, cellule, nouvelle);
            Some(copie)
        } else {
            None
        };
        if let Some(c) = &copie {
            impact.saisie_apres = c.input(feuille, cellule).to_string();
        }
        for (s, c, distance, total) in chaine {
            let avant = self.value(s, c);
            let apres = copie
                .as_ref()
                .map_or_else(|| avant.clone(), |w| w.value(s, c));
            impact.dependants.push(Dependant {
                feuille: s,
                cellule: c,
                avant,
                apres,
                total,
                distance,
                libelle: self.libelle(s, c),
            });
        }
        impact.dependants.sort_by(|a, b| {
            (!a.total, a.feuille, a.cellule.row, a.cellule.col).cmp(&(
                !b.total,
                b.feuille,
                b.cellule.row,
                b.cellule.col,
            ))
        });
        impact
    }

    /// Libellé lisible d'une cellule, tiré du premier texte rencontré à sa gauche
    /// (l'intitulé de la ligne) et au-dessus (l'en-tête de la colonne) : « Solde ·
    /// Décembre ». `None` quand il n'y a ni l'un ni l'autre.
    pub fn libelle(&self, feuille: usize, cellule: CellRef) -> Option<String> {
        let feuille_ = self.sheets.get(feuille)?;
        let texte = |r: CellRef| -> Option<String> {
            let cell = feuille_.cells.get(&r)?;
            if cell.input.is_empty() {
                return None;
            }
            let v = self.value(feuille, r);
            let t = v.as_text()?.trim();
            (!t.is_empty()).then(|| t.chars().take(40).collect())
        };
        let ligne = (cellule.col.saturating_sub(PORTEE_LIBELLE)..cellule.col)
            .rev()
            .find_map(|col| texte(CellRef::new(cellule.row, col)));
        let colonne = (cellule.row.saturating_sub(PORTEE_LIBELLE)..cellule.row)
            .rev()
            .find_map(|row| texte(CellRef::new(row, cellule.col)));
        match (ligne, colonne) {
            (Some(l), Some(c)) if l != c => Some(format!("{l} · {c}")),
            (Some(l), _) => Some(l),
            (None, c) => c,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    /// Un budget : intitulés en colonne A, mois en ligne 1, un solde en bas.
    fn budget() -> Workbook {
        let mut wb = Workbook::new();
        wb.set_input(0, c("B1"), "Novembre");
        wb.set_input(0, c("C1"), "Décembre");
        wb.set_input(0, c("A2"), "Salaire");
        wb.set_input(0, c("A3"), "Loyer");
        wb.set_input(0, c("A4"), "Courses");
        wb.set_input(0, c("A5"), "Solde");
        for (col, salaire) in [("B", "2000"), ("C", "2000")] {
            wb.set_input(0, c(&format!("{col}2")), salaire);
            wb.set_input(0, c(&format!("{col}3")), "-700");
            wb.set_input(0, c(&format!("{col}4")), "-300");
            wb.set_input(0, c(&format!("{col}5")), &format!("=SOMME({col}2:{col}4)"));
        }
        // Le solde de décembre reporte celui de novembre.
        wb.set_input(0, c("C6"), "=B5+C5");
        wb.set_input(0, c("A6"), "Cumul");
        wb
    }

    #[test]
    fn libelles_lignes_et_colonnes() {
        let wb = budget();
        assert_eq!(wb.libelle(0, c("C5")).as_deref(), Some("Solde · Décembre"));
        assert_eq!(wb.libelle(0, c("B3")).as_deref(), Some("Loyer · Novembre"));
        assert_eq!(wb.libelle(0, c("A1")), None);
        assert_eq!(wb.libelle(7, c("A1")), None);
    }

    #[test]
    fn dependants_directs_et_totaux() {
        let wb = budget();
        let i = wb.dependants(0, c("B4"));
        assert!(!i.simule());
        let cellules: Vec<_> = i
            .dependants
            .iter()
            .map(|d| (d.cellule, d.distance, d.total))
            .collect();
        // Le cumul C6 (total) d'abord, puis l'étape B5.
        assert_eq!(cellules, vec![(c("C6"), 2, true), (c("B5"), 1, false)]);
        assert_eq!(i.modifies(), 0);
        assert!(i.principal().is_none());
        // Une valeur que rien n'utilise n'a aucun dépendant.
        assert!(wb.dependants(0, c("A2")).dependants.is_empty());
    }

    #[test]
    fn simulation_sans_toucher_au_classeur() {
        let wb = budget();
        let i = wb.impact(0, c("C4"), "-530");
        assert!(i.simule());
        assert_eq!(i.modifies(), 2);
        assert_eq!(i.totaux_modifies(), 1);
        let p = i.principal().unwrap();
        assert_eq!(p.cellule, c("C6"));
        assert_eq!(
            (p.avant.clone(), p.apres.clone()),
            (Value::Number(2000.0), Value::Number(1770.0))
        );
        assert_eq!(p.ecart(), Some(-230.0));
        assert_eq!(p.libelle.as_deref(), Some("Cumul · Décembre"));
        // Le classeur n'a pas bougé.
        assert_eq!(wb.input(0, c("C4")), "-300");
        assert_eq!(wb.value(0, c("C6")), Value::Number(2000.0));
    }

    #[test]
    fn effacer_et_formule() {
        let wb = budget();
        let effacer = wb.impact(0, c("B2"), "");
        let p = effacer.principal().unwrap();
        assert_eq!(p.ecart(), Some(-2000.0));
        // Une formule saisie est normalisée comme dans la grille.
        let f = wb.impact(0, c("B2"), "=1000*2,5");
        assert!(f.saisie_apres.starts_with('='));
        assert_eq!(f.principal().unwrap().ecart(), Some(500.0));
        // Même saisie : rien ne bouge.
        let meme = wb.impact(0, c("B2"), "2000");
        assert!(!meme.simule());
        assert_eq!(meme.modifies(), 0);
    }

    #[test]
    fn autres_feuilles_grandes_plages_et_circularite() {
        let mut wb = budget();
        wb.add_sheet();
        let nom = wb.sheets[0].name.clone();
        wb.set_input(1, c("A1"), &format!("=SOMME('{nom}'!C1:C10000)"));
        let i = wb.impact(0, c("C2"), "2100");
        assert!(
            i.dependants
                .iter()
                .any(|d| d.feuille == 1 && d.cellule == c("A1") && d.total && d.change()),
            "{i:?}"
        );
        // Une référence circulaire ne boucle pas et n'inclut pas la cellule elle-même.
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "=B1+1");
        wb.set_input(0, c("B1"), "=A1+1");
        let i = wb.dependants(0, c("A1"));
        assert_eq!(i.dependants.len(), 1);
        assert_eq!(i.dependants[0].cellule, c("B1"));
        // Feuille ou cellule hors limites : impact vide, sans panique.
        assert!(wb.impact(9, c("A1"), "3").dependants.is_empty());
        assert!(
            wb.impact(0, CellRef::new(u32::MAX - 1, u32::MAX - 1), "3")
                .dependants
                .is_empty()
        );
    }
}
