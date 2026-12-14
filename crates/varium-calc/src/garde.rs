//! « Garde-fou des totaux » : une règle épinglée sur une cellule (« ce solde ne doit
//! jamais être négatif », « ce total doit rester égal à 100 % »), vérifiée en
//! permanence et, surtout, **avant** chaque saisie.
//!
//! Les garde-fous sont enregistrés avec la feuille ([`crate::Sheet::gardes`]) et
//! suivent leur cellule quand on insère ou supprime des lignes et des colonnes.
//! [`Workbook::gardes_franchis`] rend ceux qui ne sont pas respectés maintenant ;
//! [`Workbook::gardes_menaces`] dit, à partir d'une saisie simulée par « Qui dépend
//! de moi ? » ([`Workbook::impact`]), ceux que la saisie en cours ferait franchir,
//! avant même de la valider.

use serde::{Deserialize, Serialize};

use crate::impact::Impact;
use crate::refs::CellRef;
use crate::value::Value;
use crate::workbook::Workbook;

/// Nombre maximal de garde-fous par feuille (au-delà, les nouveaux sont refusés).
pub const MAX_GARDES: usize = 500;

/// La règle d'un garde-fou.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "regle", rename_all = "snake_case")]
pub enum RegleGarde {
    /// Jamais négatif (zéro est permis).
    Positif,
    /// Au moins `valeur`.
    Minimum { valeur: f64 },
    /// Au plus `valeur`.
    Maximum { valeur: f64 },
    /// Entre `min` et `max`, bornes comprises.
    Entre { min: f64, max: f64 },
    /// Toujours égal à `valeur` (à l'arrondi près : 100 % = 1).
    Egal { valeur: f64 },
}

impl RegleGarde {
    /// La valeur respecte-t-elle la règle ? Une erreur de calcul (`#DIV/0!`…) ne
    /// respecte jamais rien ; une cellule vide compte pour zéro ; un texte ou un
    /// booléen n'est pas concerné (la règle porte sur des nombres).
    pub fn respectee(&self, v: &Value) -> bool {
        let n = match v {
            Value::Number(n) => *n,
            Value::Empty => 0.0,
            Value::Error(_) => return false,
            Value::Text(_) | Value::Bool(_) => return true,
        };
        if !n.is_finite() {
            return false;
        }
        // Tolérance d'arrondi : 0,1 + 0,2 doit bien faire 0,3.
        let tol = |x: f64| 1e-9 * x.abs().max(1.0);
        match *self {
            RegleGarde::Positif => n >= -tol(0.0),
            RegleGarde::Minimum { valeur } => n >= valeur - tol(valeur),
            RegleGarde::Maximum { valeur } => n <= valeur + tol(valeur),
            RegleGarde::Entre { min, max } => {
                let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
                n >= lo - tol(lo) && n <= hi + tol(hi)
            }
            RegleGarde::Egal { valeur } => (n - valeur).abs() <= tol(valeur),
        }
    }

    /// La règle est-elle utilisable (bornes finies) ?
    pub fn valide(&self) -> bool {
        match *self {
            RegleGarde::Positif => true,
            RegleGarde::Minimum { valeur }
            | RegleGarde::Maximum { valeur }
            | RegleGarde::Egal { valeur } => valeur.is_finite(),
            RegleGarde::Entre { min, max } => min.is_finite() && max.is_finite(),
        }
    }
}

/// Un garde-fou épinglé sur une cellule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GardeFou {
    pub cellule: CellRef,
    #[serde(flatten)]
    pub regle: RegleGarde,
    /// Remarque libre de l'utilisateur (« le compte joint ne doit pas être à
    /// découvert »), rappelée dans l'alerte.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Un garde-fou franchi (ou qui le serait).
#[derive(Clone, Debug, PartialEq)]
pub struct AlerteGarde {
    pub feuille: usize,
    pub garde: GardeFou,
    /// Valeur actuelle, et valeur après la saisie simulée (égales hors simulation).
    pub avant: Value,
    pub apres: Value,
    /// Le garde-fou était déjà franchi avant la saisie.
    pub deja: bool,
    /// Libellé lisible de la cellule (« Solde · Décembre »), s'il y en a.
    pub libelle: Option<String>,
}

impl Workbook {
    /// Le garde-fou épinglé sur une cellule, s'il y en a un.
    pub fn garde(&self, feuille: usize, cellule: CellRef) -> Option<&GardeFou> {
        self.sheets
            .get(feuille)?
            .gardes
            .iter()
            .find(|g| g.cellule == cellule)
    }

    /// Tous les garde-fous du classeur, avec leur feuille.
    pub fn gardes(&self) -> impl Iterator<Item = (usize, &GardeFou)> + '_ {
        self.sheets
            .iter()
            .enumerate()
            .flat_map(|(s, f)| f.gardes.iter().map(move |g| (s, g)))
    }

    /// Épingle (ou remplace) le garde-fou d'une cellule. Rend `false` si la feuille
    /// n'existe pas, si la règle est invalide ou si la feuille en a déjà trop.
    pub fn poser_garde(&mut self, feuille: usize, garde: GardeFou) -> bool {
        if !garde.regle.valide() {
            return false;
        }
        let Some(f) = self.sheets.get_mut(feuille) else {
            return false;
        };
        if let Some(g) = f.gardes.iter_mut().find(|g| g.cellule == garde.cellule) {
            *g = garde;
        } else {
            if f.gardes.len() >= MAX_GARDES {
                return false;
            }
            f.gardes.push(garde);
            f.gardes.sort_by_key(|g| g.cellule);
        }
        // Le numéro de calcul change : les écrans qui suivent le classeur se rafraîchissent.
        self.invalidate();
        true
    }

    /// Retire le garde-fou d'une cellule ; `false` s'il n'y en avait pas.
    pub fn retirer_garde(&mut self, feuille: usize, cellule: CellRef) -> bool {
        let Some(f) = self.sheets.get_mut(feuille) else {
            return false;
        };
        let avant = f.gardes.len();
        f.gardes.retain(|g| g.cellule != cellule);
        let retire = f.gardes.len() != avant;
        if retire {
            self.invalidate();
        }
        retire
    }

    /// Les garde-fous franchis en ce moment.
    pub fn gardes_franchis(&self) -> Vec<AlerteGarde> {
        self.gardes()
            .filter_map(|(s, g)| {
                let v = self.value(s, g.cellule);
                (!g.regle.respectee(&v)).then(|| AlerteGarde {
                    feuille: s,
                    garde: g.clone(),
                    avant: v.clone(),
                    apres: v,
                    deja: true,
                    libelle: self.libelle(s, g.cellule),
                })
            })
            .collect()
    }

    /// Les garde-fous que la saisie simulée par `impact` franchirait (y compris
    /// ceux qui l'étaient déjà et le resteraient, marqués `deja`). Les cellules
    /// gardées sont lues parmi les dépendants simulés ; la cellule saisie elle-même,
    /// si elle est gardée, est recalculée sur une copie.
    pub fn gardes_menaces(&self, impact: &Impact) -> Vec<AlerteGarde> {
        if impact.saisie_apres == impact.saisie_avant || self.gardes().next().is_none() {
            return Vec::new();
        }
        let mut alertes = Vec::new();
        for (s, g) in self.gardes() {
            let apres = if (s, g.cellule) == (impact.feuille, impact.cellule) {
                let mut copie = self.clone();
                copie.set_input(s, g.cellule, &impact.saisie_apres);
                copie.value(s, g.cellule)
            } else if let Some(d) = impact
                .dependants
                .iter()
                .find(|d| (d.feuille, d.cellule) == (s, g.cellule))
            {
                d.apres.clone()
            } else {
                continue;
            };
            if g.regle.respectee(&apres) {
                continue;
            }
            let avant = self.value(s, g.cellule);
            alertes.push(AlerteGarde {
                feuille: s,
                garde: g.clone(),
                deja: !g.regle.respectee(&avant),
                avant,
                apres,
                libelle: self.libelle(s, g.cellule),
            });
        }
        alertes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    fn budget() -> Workbook {
        let mut wb = Workbook::new();
        wb.set_input(0, c("A1"), "Recettes");
        wb.set_input(0, c("B1"), "1000");
        wb.set_input(0, c("A2"), "Dépenses");
        wb.set_input(0, c("B2"), "800");
        wb.set_input(0, c("A3"), "Solde");
        wb.set_input(0, c("B3"), "=B1-B2");
        wb
    }

    fn positif(cellule: &str) -> GardeFou {
        GardeFou {
            cellule: c(cellule),
            regle: RegleGarde::Positif,
            note: String::new(),
        }
    }

    #[test]
    fn regles() {
        let n = Value::Number;
        assert!(RegleGarde::Positif.respectee(&n(0.0)));
        assert!(!RegleGarde::Positif.respectee(&n(-0.01)));
        assert!(RegleGarde::Positif.respectee(&Value::Empty));
        assert!(RegleGarde::Positif.respectee(&Value::Text("x".into())));
        assert!(!RegleGarde::Positif.respectee(&Value::Error(crate::value::CalcError::Div0)));
        assert!(RegleGarde::Egal { valeur: 0.3 }.respectee(&n(0.1 + 0.2)));
        assert!(!RegleGarde::Egal { valeur: 1.0 }.respectee(&n(0.99)));
        assert!(
            RegleGarde::Entre {
                min: 10.0,
                max: 0.0
            }
            .respectee(&n(5.0))
        );
        assert!(
            !RegleGarde::Entre {
                min: 0.0,
                max: 10.0
            }
            .respectee(&n(11.0))
        );
        assert!(RegleGarde::Minimum { valeur: 5.0 }.respectee(&n(5.0)));
        assert!(!RegleGarde::Maximum { valeur: 5.0 }.respectee(&n(5.5)));
        assert!(!RegleGarde::Positif.respectee(&n(f64::NAN)));
        assert!(
            !RegleGarde::Egal {
                valeur: f64::INFINITY
            }
            .valide()
        );
    }

    #[test]
    fn saisie_qui_franchirait_le_garde_fou() {
        let mut wb = budget();
        assert!(wb.poser_garde(0, positif("B3")));
        assert!(wb.gardes_franchis().is_empty());
        // Une dépense de 1 200 rendrait le solde négatif : prévenu avant de valider.
        let impact = wb.impact(0, c("B2"), "1200");
        let alertes = wb.gardes_menaces(&impact);
        assert_eq!(alertes.len(), 1);
        let a = &alertes[0];
        assert_eq!(a.garde.cellule, c("B3"));
        assert_eq!(a.avant, Value::Number(200.0));
        assert_eq!(a.apres, Value::Number(-200.0));
        assert!(!a.deja);
        assert_eq!(a.libelle.as_deref(), Some("Solde"));
        // Le classeur n'a pas bougé.
        assert_eq!(wb.value(0, c("B3")), Value::Number(200.0));
        // Une saisie sans danger ne dit rien.
        let impact = wb.impact(0, c("B2"), "900");
        assert!(wb.gardes_menaces(&impact).is_empty());
        // Une fois validée, la saisie dangereuse apparaît parmi les franchis.
        wb.set_input(0, c("B2"), "1200");
        let franchis = wb.gardes_franchis();
        assert_eq!(franchis.len(), 1);
        assert!(franchis[0].deja);
    }

    #[test]
    fn cellule_gardee_saisie_directement() {
        let mut wb = budget();
        wb.poser_garde(
            0,
            GardeFou {
                cellule: c("B1"),
                regle: RegleGarde::Entre {
                    min: 0.0,
                    max: 5000.0,
                },
                note: "Plafond".into(),
            },
        );
        let impact = wb.impact(0, c("B1"), "9000");
        let alertes = wb.gardes_menaces(&impact);
        assert_eq!(alertes.len(), 1);
        assert_eq!(alertes[0].apres, Value::Number(9000.0));
        assert!(wb.gardes_menaces(&wb.impact(0, c("B1"), "4000")).is_empty());
    }

    #[test]
    fn total_a_cent_pour_cent_entre_feuilles() {
        let mut wb = Workbook::new();
        let parts = wb.add_sheet();
        assert!(wb.rename_sheet(parts, "Parts"));
        wb.set_input(1, c("A1"), "50 %");
        wb.set_input(1, c("A2"), "50 %");
        wb.set_input(0, c("A1"), "=SOMME(Parts!A1:A2)");
        wb.poser_garde(
            0,
            GardeFou {
                cellule: c("A1"),
                regle: RegleGarde::Egal { valeur: 1.0 },
                note: String::new(),
            },
        );
        assert!(wb.gardes_franchis().is_empty());
        let alertes = wb.gardes_menaces(&wb.impact(1, c("A2"), "40 %"));
        assert_eq!(alertes.len(), 1);
        assert_eq!(alertes[0].feuille, 0);
    }

    #[test]
    fn poser_remplacer_retirer() {
        let mut wb = budget();
        assert!(wb.poser_garde(0, positif("B3")));
        assert!(wb.poser_garde(
            0,
            GardeFou {
                cellule: c("B3"),
                regle: RegleGarde::Minimum { valeur: 100.0 },
                note: String::new(),
            }
        ));
        assert_eq!(wb.gardes().count(), 1);
        assert_eq!(
            wb.garde(0, c("B3")).map(|g| g.regle),
            Some(RegleGarde::Minimum { valeur: 100.0 })
        );
        assert!(!wb.poser_garde(9, positif("B3")));
        assert!(!wb.poser_garde(
            0,
            GardeFou {
                cellule: c("C1"),
                regle: RegleGarde::Maximum { valeur: f64::NAN },
                note: String::new(),
            }
        ));
        assert!(wb.retirer_garde(0, c("B3")));
        assert!(!wb.retirer_garde(0, c("B3")));
        assert!(!wb.retirer_garde(7, c("B3")));
    }

    #[test]
    fn le_garde_fou_suit_sa_cellule() {
        let mut wb = budget();
        wb.poser_garde(0, positif("B3"));
        wb.insert_rows(0, 0, 2);
        assert!(wb.garde(0, c("B5")).is_some());
        wb.insert_cols(0, 0, 1);
        assert!(wb.garde(0, c("C5")).is_some());
        wb.delete_cols(0, 0, 1);
        wb.delete_rows(0, 0, 1);
        assert!(wb.garde(0, c("B4")).is_some());
        // Sa ligne supprimée, il disparaît.
        wb.delete_rows(0, 3, 1);
        assert_eq!(wb.gardes().count(), 0);
    }

    #[test]
    fn enregistre_et_relu_et_anciens_fichiers() {
        let mut wb = budget();
        wb.poser_garde(
            0,
            GardeFou {
                cellule: c("B3"),
                regle: RegleGarde::Entre { min: 0.0, max: 2.5 },
                note: "Compte joint".into(),
            },
        );
        let json = serde_json::to_string(&wb).unwrap();
        assert!(json.contains("\"gardes\""));
        let relu: Workbook = serde_json::from_str(&json).unwrap();
        assert_eq!(relu.garde(0, c("B3")), wb.garde(0, c("B3")));
        // Un classeur enregistré avant les garde-fous s'ouvre toujours, sans garde-fou.
        // (le format d'avant : la même feuille, sans la clé « gardes »).
        let ancien = serde_json::to_string(&budget()).unwrap();
        assert!(!ancien.contains("gardes"));
        let relu: Workbook = serde_json::from_str(&ancien).unwrap();
        assert_eq!(relu.gardes().count(), 0);
        assert_eq!(relu.value(0, c("B3")), Value::Number(200.0));
    }
}
