//! « Pourquoi cette valeur a changé ? » : d'où vient l'écart d'un total.
//!
//! À l'ouverture d'un classeur, on garde un [`Repere`] : la saisie et la valeur de
//! chaque cellule. Plus tard, [`Workbook::pourquoi`] part d'une cellule (un total, un
//! solde…), remonte toutes les cellules dont elle dépend, de formule en formule et de
//! feuille en feuille, et rend celles qui ont bougé depuis le repère, avec l'ancienne
//! et la nouvelle valeur :
//!
//! - les **causes** : une valeur retapée, une formule réécrite, une cellule vidée ou
//!   remplie (c'est ce que quelqu'un a modifié) ;
//! - les **étapes** : des formules inchangées dont le résultat a suivi (les
//!   sous-totaux par lesquels l'écart est passé).
//!
//! Le calcul ne modifie rien. Les références calculées à l'exécution (`INDIRECT`,
//! `DECALER`) ne sont pas suivies : seules les références écrites dans les formules
//! comptent, comme pour l'audit des antécédents de LibreOffice.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::eval::is_formula;
use crate::parser::{collect_refs, parse};
use crate::refs::{CellRef, Range};
use crate::value::Value;
use crate::workbook::Workbook;

/// Nombre maximal de cellules parcourues en remontant les formules : au-delà,
/// l'explication est marquée tronquée plutôt que de figer l'interface.
pub const MAX_PARCOURS: usize = 200_000;

/// Nombre maximal de causes et d'étapes rendues (chacune).
pub const MAX_SOURCES: usize = 200;

/// Au-delà de cette surface, une plage est parcourue par ses cellules remplies
/// plutôt que case par case (une colonne entière compte plus d'un million de cases).
const GRANDE_PLAGE: u64 = 4_096;

/// L'état d'une feuille au moment du repère.
#[derive(Debug, Clone, Default)]
struct FeuilleRepere {
    saisies: HashMap<CellRef, String>,
    valeurs: HashMap<CellRef, Value>,
}

/// Le classeur tel qu'il était à un moment donné (en général à l'ouverture) :
/// la saisie et la valeur de chaque cellule remplie, feuille par feuille (repérée
/// par son nom, pour résister à un déplacement de feuille).
#[derive(Debug, Clone, Default)]
pub struct Repere {
    feuilles: HashMap<String, FeuilleRepere>,
}

impl Repere {
    /// Nombre de cellules remplies au moment du repère.
    pub fn cellules(&self) -> usize {
        self.feuilles.values().map(|f| f.saisies.len()).sum()
    }

    fn feuille(&self, nom: &str) -> Option<&FeuilleRepere> {
        self.feuilles.get(&nom.to_lowercase())
    }
}

/// Ce qui a changé dans une cellule source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NatureChangement {
    /// Une valeur tapée a été modifiée, effacée ou ajoutée.
    Saisie,
    /// La formule elle-même a été réécrite (ou remplacée par une valeur, ou l'inverse).
    Formule,
    /// Une formule inchangée dont le résultat a suivi : une étape du calcul.
    Recalcul,
}

/// Une cellule dont la cellule étudiée dépend et qui a changé depuis le repère.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceChangee {
    pub feuille: usize,
    pub cellule: CellRef,
    pub nature: NatureChangement,
    pub avant: Value,
    pub apres: Value,
    /// Saisies avant et après (utile quand une formule a été réécrite).
    pub saisie_avant: String,
    pub saisie_apres: String,
}

impl SourceChangee {
    /// Écart numérique (après − avant) quand les deux valeurs sont des nombres
    /// (une cellule vide compte pour zéro).
    pub fn ecart(&self) -> Option<f64> {
        ecart(&self.avant, &self.apres)
    }
}

/// La réponse à « Pourquoi cette valeur a changé ? ».
#[derive(Debug, Clone, PartialEq)]
pub struct Explication {
    pub feuille: usize,
    pub cellule: CellRef,
    /// Valeur au moment du repère, et valeur actuelle.
    pub avant: Value,
    pub apres: Value,
    /// Ce que quelqu'un a modifié (valeurs tapées, formules réécrites), y compris
    /// la cellule étudiée elle-même si on l'a retapée.
    pub causes: Vec<SourceChangee>,
    /// Les formules inchangées dont le résultat a suivi.
    pub etapes: Vec<SourceChangee>,
    /// Nombre de cellules parcourues (la cellule étudiée et tout ce dont elle dépend).
    pub parcourues: usize,
    /// Le parcours ou la liste a été coupé (classeur immense).
    pub tronque: bool,
}

impl Explication {
    /// La valeur de la cellule a-t-elle changé depuis le repère ?
    pub fn a_change(&self) -> bool {
        self.avant != self.apres
    }

    /// Écart numérique (après − avant), si les deux valeurs sont des nombres.
    pub fn ecart(&self) -> Option<f64> {
        ecart(&self.avant, &self.apres)
    }

    /// Les cellules à mettre en évidence dans la grille : (feuille, cellule, cause ?).
    pub fn cellules(&self) -> impl Iterator<Item = (usize, CellRef, bool)> + '_ {
        self.causes
            .iter()
            .map(|s| (s.feuille, s.cellule, true))
            .chain(self.etapes.iter().map(|s| (s.feuille, s.cellule, false)))
    }
}

fn nombre(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => Some(*n),
        Value::Empty => Some(0.0),
        _ => None,
    }
}

fn ecart(avant: &Value, apres: &Value) -> Option<f64> {
    if avant.is_empty() && apres.is_empty() {
        return None;
    }
    Some(nombre(apres)? - nombre(avant)?)
}

impl Workbook {
    /// Prend un repère : l'état actuel de chaque cellule remplie, pour pouvoir
    /// expliquer plus tard ce qui a changé (voir [`Workbook::pourquoi`]).
    pub fn repere(&self) -> Repere {
        let calcul = self.computed();
        let mut feuilles = HashMap::new();
        for (i, feuille) in self.sheets.iter().enumerate() {
            let saisies: HashMap<CellRef, String> = feuille
                .cells
                .iter()
                .filter(|(_, c)| !c.input.is_empty())
                .map(|(r, c)| (*r, c.input.clone()))
                .collect();
            let valeurs = calcul
                .values
                .get(i)
                .map(|m| {
                    m.iter()
                        .filter(|(_, v)| !v.is_empty())
                        .map(|(r, v)| (*r, v.clone()))
                        .collect()
                })
                .unwrap_or_default();
            feuilles
                .entry(feuille.name.to_lowercase())
                .or_insert(FeuilleRepere { saisies, valeurs });
        }
        Repere { feuilles }
    }

    /// « Pourquoi cette valeur a changé ? » : remonte les cellules dont dépend
    /// `cellule` (de la feuille `feuille`) et rend celles qui ont changé depuis
    /// `repere`. Ne modifie rien ; une feuille ou une cellule hors limites donne une
    /// explication vide.
    pub fn pourquoi(&self, feuille: usize, cellule: CellRef, repere: &Repere) -> Explication {
        let calcul = self.computed();
        let noms = crate::eval::sheet_resolver(&self.sheets);
        let resoudre = |n: &str| noms.get(&n.to_lowercase()).copied();
        let reperes: Vec<Option<&FeuilleRepere>> = self
            .sheets
            .iter()
            .map(|f| repere.feuille(&f.name))
            .collect();

        let saisie = |s: usize, c: CellRef| -> &str {
            self.sheets
                .get(s)
                .and_then(|f| f.cells.get(&c))
                .map_or("", |c| c.input.as_str())
        };
        let valeur = |s: usize, c: CellRef| -> Value {
            calcul
                .values
                .get(s)
                .and_then(|m| m.get(&c))
                .cloned()
                .unwrap_or_default()
        };
        let saisie_avant = |s: usize, c: CellRef| -> &str {
            reperes
                .get(s)
                .copied()
                .flatten()
                .and_then(|f| f.saisies.get(&c))
                .map_or("", String::as_str)
        };
        let valeur_avant = |s: usize, c: CellRef| -> Value {
            reperes
                .get(s)
                .copied()
                .flatten()
                .and_then(|f| f.valeurs.get(&c))
                .cloned()
                .unwrap_or_default()
        };

        let mut explication = Explication {
            feuille,
            cellule,
            avant: valeur_avant(feuille, cellule),
            apres: valeur(feuille, cellule),
            causes: Vec::new(),
            etapes: Vec::new(),
            parcourues: 0,
            tronque: false,
        };
        if feuille >= self.sheets.len() {
            explication.avant = Value::Empty;
            return explication;
        }

        let mut vues: HashSet<(usize, CellRef)> = HashSet::new();
        let mut file: VecDeque<(usize, CellRef)> = VecDeque::new();
        vues.insert((feuille, cellule));
        file.push_back((feuille, cellule));
        let mut plages: Vec<(usize, Range)> = Vec::new();

        while let Some((s, c)) = file.pop_front() {
            explication.parcourues += 1;
            let (ici, la) = (saisie(s, c), saisie_avant(s, c));
            let (apres, avant) = (valeur(s, c), valeur_avant(s, c));
            let nature = if ici != la {
                Some(if is_formula(ici) || is_formula(la) {
                    NatureChangement::Formule
                } else {
                    NatureChangement::Saisie
                })
            } else if avant != apres && (s, c) != (feuille, cellule) {
                Some(NatureChangement::Recalcul)
            } else {
                None
            };
            if let Some(nature) = nature {
                let liste = if nature == NatureChangement::Recalcul {
                    &mut explication.etapes
                } else {
                    &mut explication.causes
                };
                if liste.len() < MAX_SOURCES {
                    liste.push(SourceChangee {
                        feuille: s,
                        cellule: c,
                        nature,
                        avant,
                        apres,
                        saisie_avant: la.to_string(),
                        saisie_apres: ici.to_string(),
                    });
                } else {
                    explication.tronque = true;
                }
            }

            if !is_formula(ici) {
                continue;
            }
            let Ok(expr) = parse(ici, s, &resoudre) else {
                continue;
            };
            plages.clear();
            collect_refs(&expr, &mut plages);
            for &(ps, plage) in &plages {
                if ps >= self.sheets.len() {
                    continue;
                }
                let mut ajouter = |r: CellRef| {
                    if vues.len() >= MAX_PARCOURS {
                        explication.tronque = true;
                        return;
                    }
                    if vues.insert((ps, r)) {
                        file.push_back((ps, r));
                    }
                };
                if plage.area() <= GRANDE_PLAGE {
                    for r in plage.iter() {
                        if !saisie(ps, r).is_empty() || !saisie_avant(ps, r).is_empty() {
                            ajouter(r);
                        }
                    }
                } else {
                    // Grande plage : seulement les cellules remplies, maintenant ou au
                    // moment du repère (une cellule vidée compte aussi).
                    let mut dedans: Vec<CellRef> = self.sheets[ps]
                        .cells
                        .iter()
                        .filter(|(r, cell)| plage.contains(**r) && !cell.input.is_empty())
                        .map(|(r, _)| *r)
                        .collect();
                    if let Some(f) = reperes.get(ps).copied().flatten() {
                        dedans.extend(f.saisies.keys().filter(|r| plage.contains(**r)));
                    }
                    dedans.sort_unstable();
                    dedans.dedup();
                    for r in dedans {
                        ajouter(r);
                    }
                }
            }
        }

        let ordre = |a: &SourceChangee, b: &SourceChangee| {
            (a.feuille, a.cellule.row, a.cellule.col).cmp(&(
                b.feuille,
                b.cellule.row,
                b.cellule.col,
            ))
        };
        explication.causes.sort_by(ordre);
        explication.etapes.sort_by(ordre);
        explication
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    /// Un petit budget : trois dépenses, un sous-total, un total avec une marge.
    fn budget() -> Workbook {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "100");
        wb.set_input(0, c("A2"), "200");
        wb.set_input(0, c("A3"), "300");
        wb.set_input(0, c("A4"), "=SOMME(A1:A3)");
        wb.set_input(0, c("B1"), "50");
        wb.set_input(0, c("B4"), "=A4+B1");
        wb.set_input(0, c("C9"), "999");
        wb
    }

    #[test]
    fn rien_na_change() {
        let wb = budget();
        let repere = wb.repere();
        let e = wb.pourquoi(0, c("B4"), &repere);
        assert!(!e.a_change());
        assert!(e.causes.is_empty() && e.etapes.is_empty());
        assert_eq!(e.apres, Value::Number(650.0));
        // B4, A4, B1, A1, A2, A3 : la cellule hors calcul (C9) n'est pas parcourue.
        assert_eq!(e.parcourues, 6);
    }

    #[test]
    fn une_valeur_retapee_et_ses_etapes() {
        let mut wb = budget();
        let repere = wb.repere();
        wb.set_input(0, c("A2"), "230");
        wb.set_input(0, c("C9"), "1"); // sans rapport avec le total
        let e = wb.pourquoi(0, c("B4"), &repere);
        assert!(e.a_change());
        assert_eq!(e.ecart(), Some(30.0));
        assert_eq!(e.causes.len(), 1);
        let cause = &e.causes[0];
        assert_eq!(cause.cellule, c("A2"));
        assert_eq!(cause.nature, NatureChangement::Saisie);
        assert_eq!(
            (cause.avant.clone(), cause.apres.clone()),
            (Value::Number(200.0), Value::Number(230.0))
        );
        assert_eq!(cause.ecart(), Some(30.0));
        // Le sous-total A4 a suivi : c'est une étape.
        assert_eq!(e.etapes.len(), 1);
        assert_eq!(e.etapes[0].cellule, c("A4"));
        assert_eq!(e.etapes[0].nature, NatureChangement::Recalcul);
        assert_eq!(e.cellules().count(), 2);
    }

    #[test]
    fn formule_reecrite_cellule_videe_et_ajoutee() {
        let mut wb = budget();
        let repere = wb.repere();
        wb.set_input(0, c("A4"), "=SOMME(A1:A2)");
        wb.set_input(0, c("A1"), "");
        let e = wb.pourquoi(0, c("B4"), &repere);
        let natures: Vec<_> = e.causes.iter().map(|s| (s.cellule, s.nature)).collect();
        assert_eq!(
            natures,
            vec![
                (c("A1"), NatureChangement::Saisie),
                (c("A4"), NatureChangement::Formule)
            ]
        );
        assert_eq!(e.causes[0].apres, Value::Empty);
        assert_eq!(e.causes[1].saisie_avant, "=SOMME(A1:A3)");
        assert_eq!(e.ecart(), Some(-400.0));

        // Une cellule remplie après coup dans une plage est retrouvée.
        let repere = wb.repere();
        wb.set_input(0, c("A1"), "5");
        let e = wb.pourquoi(0, c("B4"), &repere);
        assert_eq!(e.causes.len(), 1);
        assert_eq!(e.causes[0].avant, Value::Empty);
        assert_eq!(e.ecart(), Some(5.0));
    }

    #[test]
    fn la_cellule_etudiee_retapee() {
        let mut wb = budget();
        let repere = wb.repere();
        wb.set_input(0, c("B4"), "700");
        let e = wb.pourquoi(0, c("B4"), &repere);
        assert_eq!(e.causes.len(), 1);
        assert_eq!(e.causes[0].cellule, c("B4"));
        assert_eq!(e.causes[0].nature, NatureChangement::Formule);
        // Une valeur tapée ne dépend de rien : rien d'autre n'est parcouru.
        assert_eq!(e.parcourues, 1);
    }

    #[test]
    fn entre_feuilles_et_grande_plage() {
        let mut wb = Workbook::new();
        let f2 = wb.add_sheet();
        let nom = crate::refs::quote_sheet_name(&wb.sheets[f2].name);
        wb.set_input(f2, c("A1"), "10");
        wb.set_input(f2, c("A500"), "20");
        wb.set_input(0, c("B1"), &format!("=SOMME({nom}!A1:A10000)"));
        let repere = wb.repere();
        wb.set_input(f2, c("A500"), "25");
        wb.set_input(f2, c("A9000"), "1");
        // Déplacer la feuille ne trompe pas le repère (il suit les noms).
        wb.move_sheet(f2, 0);
        let e = wb.pourquoi(1, c("B1"), &repere);
        assert_eq!(e.ecart(), Some(6.0));
        let causes: Vec<_> = e.causes.iter().map(|s| (s.feuille, s.cellule)).collect();
        assert_eq!(causes, vec![(0, c("A500")), (0, c("A9000"))]);
    }

    #[test]
    fn references_circulaires_et_hors_limites() {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "=B1+1");
        wb.set_input(0, c("B1"), "=A1+1");
        let repere = wb.repere();
        let e = wb.pourquoi(0, c("A1"), &repere);
        assert_eq!(e.parcourues, 2);
        let e = wb.pourquoi(7, c("A1"), &repere);
        assert!(!e.a_change() && e.parcourues == 0);
        // Un repère vide (classeur créé depuis) : tout est nouveau.
        let e = wb.pourquoi(0, c("A1"), &Repere::default());
        assert_eq!(e.causes.len(), 2);
    }

    #[test]
    fn textes_et_erreurs_sans_ecart() {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "bonjour");
        wb.set_input(0, c("A2"), "=A1");
        let repere = wb.repere();
        wb.set_input(0, c("A1"), "=1/0");
        let e = wb.pourquoi(0, c("A2"), &repere);
        assert!(e.a_change());
        assert_eq!(e.ecart(), None);
        assert_eq!(e.causes[0].ecart(), None);
    }
}
