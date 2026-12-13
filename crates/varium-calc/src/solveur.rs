//! Valeur cible et Solveur, comme dans Excel et LibreOffice Calc.
//!
//! - [`Workbook::goal_seek`] cherche la valeur d'une cellule qui donne à une
//!   formule le résultat voulu (sécante, puis encadrement et méthode de Brent).
//! - [`Workbook::solve`] maximise, minimise ou amène à une valeur une cellule
//!   objectif en changeant des cellules variables, sous contraintes (≤, ≥, =,
//!   entier, binaire). Le modèle est sondé : s'il est linéaire, il est résolu
//!   exactement par le simplexe en deux phases (séparation et évaluation pour
//!   les entiers) avec un rapport de sensibilité ; sinon par Nelder–Mead avec
//!   pénalités (optimum local, sans dérivées).
//!
//! Les cellules variables reçoivent la solution trouvée ; en cas d'échec, leurs
//! saisies d'origine sont remises. [`SolverResult::original`] garde ces saisies
//! pour « Restaurer les valeurs d'origine ».

use crate::eval::is_formula;
use crate::i18n::message_in;
use crate::optim::{Lp, LpIssue, Sens, branch_and_bound, nelder_mead};
use crate::refs::{CellRef, MAX_COLS, MAX_ROWS, Range};
use crate::value::{CalcError, Value};
use crate::workbook::Workbook;
use varium_core::Lang;

/// Nombre maximal de cellules variables (comme Excel).
pub const MAX_SOLVER_VARIABLES: usize = 200;
/// Nombre maximal de contraintes (cellules contraintes, une par cellule).
pub const MAX_SOLVER_CONSTRAINTS: usize = 1000;

/// Écrit un nombre dans une saisie relue à l'identique (point décimal, exposant
/// pour les très petits et très grands nombres).
pub(crate) fn saisie_nombre(x: f64) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    let a = x.abs();
    if a != 0.0 && !(1e-6..1e15).contains(&a) {
        format!("{x:e}")
    } else {
        format!("{x}")
    }
}

/// Numéro d'une cellule en texte (`B3`).
fn nom(c: CellRef) -> String {
    c.name()
}

/// Nombre à la française pour les messages (au plus 10 chiffres significatifs).
fn nombre_fr(x: f64) -> String {
    crate::format::format_general(x)
}

// ---------------------------------------------------------------------------------
// Sonde : écrire des valeurs, recalculer, lire des résultats
// ---------------------------------------------------------------------------------

struct Sonde<'a> {
    wb: &'a mut Workbook,
    sheet: usize,
    vars: Vec<CellRef>,
    sorties: Vec<CellRef>,
    evaluations: usize,
}

impl Sonde<'_> {
    /// Valeurs des sorties pour les variables `x` (`None` : erreur ou texte).
    fn evaluer(&mut self, x: &[f64]) -> Vec<Option<f64>> {
        self.evaluations += 1;
        if let Some(sh) = self.wb.sheets.get_mut(self.sheet) {
            for (c, v) in self.vars.iter().zip(x) {
                let fmt = sh.cells.get(c).map(|c| c.format).unwrap_or_default();
                let v = if v.is_finite() { *v } else { 0.0 };
                sh.put(*c, saisie_nombre(v), fmt);
            }
        }
        self.wb.invalidate();
        self.sorties
            .iter()
            .map(|c| match self.wb.value(self.sheet, *c) {
                Value::Number(n) if n.is_finite() => Some(n),
                Value::Empty => Some(0.0),
                Value::Bool(b) => Some(f64::from(u8::from(b))),
                _ => None,
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------------
// Valeur cible
// ---------------------------------------------------------------------------------

/// Résultat d'une recherche de valeur cible réussie.
#[derive(Debug, Clone, PartialEq)]
pub struct GoalSeek {
    /// Valeur trouvée pour la cellule à modifier (déjà écrite dans la cellule).
    pub value: f64,
    /// Résultat de la formule avec cette valeur.
    pub result: f64,
    /// Nombre de recalculs effectués.
    pub iterations: usize,
}

/// Pourquoi la valeur cible n'a pas été atteinte (la cellule à modifier
/// retrouve alors sa saisie d'origine).
#[derive(Debug, Clone, PartialEq)]
pub enum GoalSeekError {
    /// Feuille ou cellule hors limites.
    InvalidCell,
    /// La valeur visée n'est pas un nombre fini.
    InvalidTarget,
    /// La cellule à définir ne contient pas de formule.
    NotAFormula,
    /// La cellule à modifier contient une formule : il faut une valeur.
    ChangingIsFormula,
    /// La formule ne dépend pas de la cellule à modifier.
    NoDependency,
    /// La formule ne donne pas de nombre (erreur ou texte).
    NotNumeric(Option<CalcError>),
    /// Aucune solution trouvée ; la meilleure approche est donnée.
    NoConvergence { best_value: f64, best_result: f64 },
}

impl GoalSeekError {
    /// Explication en français.
    pub fn message(&self) -> String {
        match self {
            GoalSeekError::InvalidCell => "Cellule ou feuille introuvable".into(),
            GoalSeekError::InvalidTarget => "La valeur à atteindre doit être un nombre".into(),
            GoalSeekError::NotAFormula => "La cellule à définir doit contenir une formule".into(),
            GoalSeekError::ChangingIsFormula => {
                "La cellule à modifier doit contenir une valeur, pas une formule".into()
            }
            GoalSeekError::NoDependency => {
                "La formule ne dépend pas de la cellule à modifier".into()
            }
            GoalSeekError::NotNumeric(Some(e)) => {
                format!("La formule donne une erreur : {}", e.code())
            }
            GoalSeekError::NotNumeric(None) => "La formule ne donne pas un nombre".into(),
            GoalSeekError::NoConvergence {
                best_value,
                best_result,
            } => format!(
                "Aucune solution trouvée ; la plus proche donne {} pour {}",
                nombre_fr(*best_result),
                nombre_fr(*best_value)
            ),
        }
    }

    /// Explication dans la langue donnée.
    pub fn message_in(&self, lang: Lang) -> String {
        message_in(lang, &self.message())
    }
}

impl std::fmt::Display for GoalSeekError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Méthode de Brent sur [a, b] encadrant un zéro de `f`.
fn brent(
    f: &mut dyn FnMut(f64) -> Option<f64>,
    mut a: f64,
    mut fa: f64,
    mut b: f64,
    mut fb: f64,
    tol_f: f64,
    max_iter: usize,
) -> (f64, f64) {
    if fa.abs() < fb.abs() {
        std::mem::swap(&mut a, &mut b);
        std::mem::swap(&mut fa, &mut fb);
    }
    let (mut c, mut fc) = (a, fa);
    let mut d = b - a;
    let mut bisection = true;
    for _ in 0..max_iter {
        if fb.abs() <= tol_f || (b - a).abs() <= 4.0 * f64::EPSILON * (1.0 + b.abs()) {
            break;
        }
        let mut s = if fa != fc && fb != fc {
            // Interpolation quadratique inverse.
            a * fb * fc / ((fa - fb) * (fa - fc))
                + b * fa * fc / ((fb - fa) * (fb - fc))
                + c * fa * fb / ((fc - fa) * (fc - fb))
        } else {
            b - fb * (b - a) / (fb - fa)
        };
        let lo = (3.0 * a + b) / 4.0;
        let hors = !((s > lo.min(b)) && (s < lo.max(b)));
        let tol = 2.0 * f64::EPSILON * (1.0 + b.abs());
        if hors
            || (bisection && (s - b).abs() >= (b - c).abs() / 2.0)
            || (!bisection && (s - b).abs() >= (c - d).abs() / 2.0)
            || (bisection && (b - c).abs() < tol)
            || (!bisection && (c - d).abs() < tol)
            || !s.is_finite()
        {
            s = (a + b) / 2.0;
            bisection = true;
        } else {
            bisection = false;
        }
        let Some(fs) = f(s) else {
            // Valeur non numérique au milieu : on se rapproche de b.
            a = (a + b) / 2.0;
            match f(a) {
                Some(v) => fa = v,
                None => break,
            }
            continue;
        };
        d = c;
        c = b;
        fc = fb;
        if fa * fs < 0.0 {
            b = s;
            fb = fs;
        } else {
            a = s;
            fa = fs;
        }
        if fa.abs() < fb.abs() {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut fa, &mut fb);
        }
    }
    (b, fb)
}

impl Workbook {
    /// Valeur cible : change `changing_cell` pour que `formula_cell` vaille
    /// `target`. En cas de succès, la valeur trouvée reste dans la cellule (un
    /// nombre) ; sinon la saisie d'origine est remise et l'erreur dit pourquoi.
    pub fn goal_seek(
        &mut self,
        sheet: usize,
        formula_cell: CellRef,
        target: f64,
        changing_cell: CellRef,
    ) -> Result<GoalSeek, GoalSeekError> {
        if sheet >= self.sheets.len()
            || formula_cell.row >= MAX_ROWS
            || formula_cell.col >= MAX_COLS
            || changing_cell.row >= MAX_ROWS
            || changing_cell.col >= MAX_COLS
        {
            return Err(GoalSeekError::InvalidCell);
        }
        if !target.is_finite() {
            return Err(GoalSeekError::InvalidTarget);
        }
        if !is_formula(self.input(sheet, formula_cell)) {
            return Err(GoalSeekError::NotAFormula);
        }
        if is_formula(self.input(sheet, changing_cell)) {
            return Err(GoalSeekError::ChangingIsFormula);
        }
        let origine = self.input(sheet, changing_cell).to_string();
        let x0 = match self.value(sheet, changing_cell) {
            Value::Number(n) if n.is_finite() => n,
            _ => 0.0,
        };
        let mut sonde = Sonde {
            wb: self,
            sheet,
            vars: vec![changing_cell],
            sorties: vec![formula_cell],
            evaluations: 0,
        };
        let res = chercher(&mut sonde, x0, target);
        let iterations = sonde.evaluations;
        match res {
            Ok((x, y)) => {
                let _ = sonde.evaluer(&[x]);
                Ok(GoalSeek {
                    value: x,
                    result: y,
                    iterations,
                })
            }
            Err(e) => {
                let fmt = self.format(sheet, changing_cell);
                if let Some(sh) = self.sheets.get_mut(sheet) {
                    sh.put(changing_cell, origine, fmt);
                }
                self.invalidate();
                Err(e)
            }
        }
    }
}

/// La recherche : renvoie (x, f(x)) ou l'erreur.
fn chercher(sonde: &mut Sonde<'_>, x0: f64, cible: f64) -> Result<(f64, f64), GoalSeekError> {
    let echelle = cible.abs().max(1.0);
    let tol_ok = 1e-7 * echelle;
    let tol_fin = 1e-13 * echelle;
    let derniere_erreur: std::cell::Cell<Option<CalcError>> = std::cell::Cell::new(None);
    let mut meilleur: Option<(f64, f64)> = None; // (x, |f|) le plus petit
    let mut points: Vec<(f64, f64)> = Vec::new();
    let f = |x: f64, sonde: &mut Sonde<'_>| -> Option<f64> {
        if !x.is_finite() || x.abs() > 1e300 {
            return None;
        }
        let v = sonde.evaluer(&[x])[0];
        if v.is_none() {
            let err = match sonde.wb.value(sonde.sheet, sonde.sorties[0]) {
                Value::Error(e) => Some(e),
                _ => None,
            };
            derniere_erreur.set(err);
        }
        v.map(|y| y - cible)
    };
    let mut noter = |x: f64, fx: f64, points: &mut Vec<(f64, f64)>| {
        points.push((x, fx));
        if meilleur.is_none_or(|(_, b)| fx.abs() < b) {
            meilleur = Some((x, fx.abs()));
        }
    };
    // Point de départ (ou un voisin qui donne un nombre).
    let mut depart = None;
    for x in [x0, x0 + 1.0, x0 - 1.0, 1.0, 10.0, -10.0, 1000.0] {
        if let Some(v) = f(x, sonde) {
            depart = Some((x, v));
            break;
        }
    }
    let Some((mut xa, mut fa)) = depart else {
        return Err(GoalSeekError::NotNumeric(derniere_erreur.get()));
    };
    noter(xa, fa, &mut points);
    if fa.abs() <= tol_fin {
        return Ok((xa, fa + cible));
    }
    let h = (xa.abs() * 0.01).max(0.01);
    let mut xb = xa + h;
    let mut fb = match f(xb, sonde) {
        Some(v) => v,
        None => {
            xb = xa - h;
            f(xb, sonde).ok_or(GoalSeekError::NotNumeric(derniere_erreur.get()))?
        }
    };
    noter(xb, fb, &mut points);
    // Sécante.
    let mut encadre: Option<(f64, f64, f64, f64)> = None;
    for _ in 0..60 {
        if fa * fb < 0.0 {
            encadre = Some((xa, fa, xb, fb));
            break;
        }
        if fb.abs() <= tol_fin {
            return Ok((xb, fb + cible));
        }
        let mut xc = if fb != fa {
            xb - fb * (xb - xa) / (fb - fa)
        } else {
            xb + 2.0 * (xb - xa)
        };
        // Pas trop grands : au plus 100 fois le précédent.
        let pas_max = 100.0 * (xb - xa).abs().max(h);
        if !xc.is_finite() || (xc - xb).abs() > pas_max {
            xc = xb + pas_max.copysign(xc - xb);
        }
        let Some(fc) = f(xc, sonde) else {
            break;
        };
        noter(xc, fc, &mut points);
        xa = xb;
        fa = fb;
        xb = xc;
        fb = fc;
    }
    // Encadrement par des pas croissants autour du départ.
    if encadre.is_none() {
        let mut tous: Vec<(f64, f64)> = points.clone();
        tous.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        encadre = tous
            .windows(2)
            .find(|w| w[0].1 * w[1].1 < 0.0)
            .map(|w| (w[0].0, w[0].1, w[1].0, w[1].1));
    }
    if encadre.is_none() {
        let (x0, f0) = points[0];
        let mut pas = h;
        'recherche: for _ in 0..80 {
            for sens in [1.0, -1.0] {
                let x = x0 + sens * pas;
                if let Some(v) = f(x, sonde) {
                    noter(x, v, &mut points);
                    if v * f0 < 0.0 {
                        encadre = Some((x0, f0, x, v));
                        break 'recherche;
                    }
                    if v.abs() <= tol_fin {
                        return Ok((x, v + cible));
                    }
                }
            }
            pas *= 2.0;
            if pas > 1e300 {
                break;
            }
        }
    }
    if let Some((a, fa, b, fb)) = encadre {
        let mut g = |x: f64| f(x, sonde);
        let (x, fx) = brent(&mut g, a, fa, b, fb, tol_fin, 300);
        noter(x, fx, &mut points);
        if fx.abs() <= tol_ok {
            return Ok((x, fx + cible));
        }
    }
    // Aucun changement mesuré : la formule ne dépend pas de la cellule.
    let premier = points[0].1;
    if points.iter().all(|p| p.1 == premier) {
        return Err(GoalSeekError::NoDependency);
    }
    let (bx, _) = meilleur.unwrap_or((x0, f64::INFINITY));
    let by = points
        .iter()
        .find(|p| p.0 == bx)
        .map(|p| p.1 + cible)
        .unwrap_or(f64::NAN);
    if (by - cible).abs() <= tol_ok {
        return Ok((bx, by));
    }
    Err(GoalSeekError::NoConvergence {
        best_value: bx,
        best_result: by,
    })
}

// ---------------------------------------------------------------------------------
// Solveur
// ---------------------------------------------------------------------------------

/// Ce que l'on cherche pour la cellule objectif.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SolverGoal {
    Maximize,
    Minimize,
    /// Atteindre cette valeur.
    Value(f64),
}

/// Nature d'une contrainte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintKind {
    LessEq,
    GreaterEq,
    Equal,
    /// Cellules variables entières.
    Integer,
    /// Cellules variables valant 0 ou 1.
    Binary,
}

/// Second membre d'une contrainte : un nombre, ou des cellules (une seule cellule
/// vaut pour toutes ; une plage de même forme que les cellules contraintes
/// donne une valeur à chacune).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConstraintRhs {
    Number(f64),
    Cells(Range),
}

/// Une contrainte : chaque cellule de `cells` est comparée au second membre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolverConstraint {
    pub cells: Range,
    pub kind: ConstraintKind,
    /// Ignoré pour `Integer` et `Binary`.
    pub rhs: ConstraintRhs,
}

/// Méthode de résolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SolverMethod {
    /// Linéaire si le modèle l'est (sondé), sinon non linéaire.
    #[default]
    Auto,
    /// Simplexe (erreur si le modèle n'est pas linéaire).
    Linear,
    /// Nelder–Mead avec pénalités.
    NonLinear,
}

/// Le modèle à résoudre (toutes les cellules sont dans la feuille `sheet`).
#[derive(Debug, Clone, PartialEq)]
pub struct SolverModel {
    pub sheet: usize,
    pub objective: CellRef,
    pub goal: SolverGoal,
    /// Cellules variables (plages).
    pub variables: Vec<Range>,
    pub constraints: Vec<SolverConstraint>,
    /// Rendre les variables sans contrainte non négatives (oui par défaut, comme Excel).
    pub non_negative: bool,
    pub method: SolverMethod,
    /// Recalculs au plus pour la méthode non linéaire.
    pub max_evaluations: usize,
    /// Nœuds au plus pour les variables entières.
    pub max_nodes: usize,
}

impl SolverModel {
    /// Un modèle sans contrainte, variables non négatives, méthode automatique.
    pub fn new(sheet: usize, objective: CellRef, goal: SolverGoal, variables: Range) -> Self {
        SolverModel {
            sheet,
            objective,
            goal,
            variables: vec![variables],
            constraints: Vec::new(),
            non_negative: true,
            method: SolverMethod::Auto,
            max_evaluations: 20_000,
            max_nodes: 5_000,
        }
    }

    /// Ajoute une contrainte (écriture chaînée).
    pub fn with(mut self, cells: Range, kind: ConstraintKind, rhs: ConstraintRhs) -> Self {
        self.constraints.push(SolverConstraint { cells, kind, rhs });
        self
    }
}

/// Issue de la résolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverStatus {
    /// Solution optimale (modèle linéaire : optimum global).
    Optimal,
    /// Solution qui respecte les contraintes, optimum local (modèle non linéaire).
    LocalOptimum,
    /// Aucune solution ne respecte toutes les contraintes.
    Infeasible,
    /// L'objectif peut croître (ou décroître) sans limite.
    Unbounded,
    /// Limite d'itérations atteinte : la meilleure solution trouvée est gardée.
    IterationLimit,
    /// Modèle incorrect (voir [`SolverResult::detail`]).
    InvalidModel,
}

/// Sensibilité d'une cellule variable (modèle linéaire sans entiers).
#[derive(Debug, Clone, PartialEq)]
pub struct VariableSensitivity {
    pub cell: CellRef,
    pub value: f64,
    /// Variation de l'objectif si la variable, nulle, était forcée à 1.
    pub reduced_cost: f64,
    pub objective_coefficient: f64,
    pub allowable_increase: f64,
    pub allowable_decrease: f64,
}

/// Sensibilité d'une contrainte (modèle linéaire sans entiers).
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintSensitivity {
    pub cell: CellRef,
    pub kind: ConstraintKind,
    /// Valeur finale de la cellule contrainte.
    pub value: f64,
    /// Variation de l'objectif par unité de second membre en plus.
    pub shadow_price: f64,
    pub rhs: f64,
    pub allowable_increase: f64,
    pub allowable_decrease: f64,
}

/// Rapport de sensibilité.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensitivity {
    pub variables: Vec<VariableSensitivity>,
    pub constraints: Vec<ConstraintSensitivity>,
}

/// Résultat du Solveur.
#[derive(Debug, Clone, PartialEq)]
pub struct SolverResult {
    pub status: SolverStatus,
    /// Valeur finale de la cellule objectif.
    pub objective: f64,
    /// Valeur de chaque cellule variable (écrites dans le classeur, sauf échec).
    pub values: Vec<(CellRef, f64)>,
    /// Saisies d'origine des cellules variables (« Restaurer les valeurs d'origine »).
    pub original: Vec<(CellRef, String)>,
    /// Le modèle a été reconnu (ou imposé) linéaire.
    pub linear: bool,
    /// Recalculs du classeur effectués.
    pub evaluations: usize,
    /// Rapport de sensibilité (modèle linéaire continu, objectif max ou min).
    pub sensitivity: Option<Sensitivity>,
    /// Précision en français pour un modèle incorrect (cellule en cause…).
    pub detail: String,
}

impl SolverResult {
    /// Message de résultat, en français.
    pub fn message(&self) -> String {
        let base = match self.status {
            SolverStatus::Optimal => "Le Solveur a trouvé une solution optimale",
            SolverStatus::LocalOptimum => {
                "Le Solveur a trouvé une solution qui respecte les contraintes (optimum local)"
            }
            SolverStatus::Infeasible => {
                "Le Solveur n'a trouvé aucune solution qui respecte toutes les contraintes"
            }
            SolverStatus::Unbounded => "L'objectif peut augmenter ou diminuer sans limite",
            SolverStatus::IterationLimit => {
                "Limite d'itérations atteinte : la meilleure solution trouvée est gardée"
            }
            SolverStatus::InvalidModel => "Modèle incorrect",
        };
        if self.detail.is_empty() {
            base.to_string()
        } else {
            format!("{base} : {}", self.detail)
        }
    }

    /// Message de résultat dans la langue donnée.
    pub fn message_in(&self, lang: Lang) -> String {
        message_in(lang, &self.message())
    }

    /// La solution respecte-t-elle le modèle (valeurs gardées dans le classeur) ?
    pub fn is_success(&self) -> bool {
        matches!(
            self.status,
            SolverStatus::Optimal | SolverStatus::LocalOptimum | SolverStatus::IterationLimit
        )
    }
}

/// Une contrainte développée : une cellule, son sens et son second membre.
#[derive(Debug, Clone, Copy)]
struct Ligne {
    cell: CellRef,
    kind: ConstraintKind,
    rhs_cell: Option<CellRef>,
    rhs: f64,
}

impl Workbook {
    /// Remet les saisies d'origine des cellules variables (après [`Workbook::solve`]).
    pub fn restore_inputs(&mut self, sheet: usize, original: &[(CellRef, String)]) {
        for (c, s) in original {
            let fmt = self.format(sheet, *c);
            if let Some(sh) = self.sheets.get_mut(sheet) {
                sh.put(*c, s.clone(), fmt);
            }
        }
        self.invalidate();
    }

    /// Le Solveur : maximise, minimise ou amène à une valeur la cellule objectif
    /// en changeant les cellules variables, sous contraintes. Le modèle est
    /// sondé : linéaire, il est résolu exactement (simplexe en deux phases,
    /// séparation et évaluation pour les entiers, rapport de sensibilité) ;
    /// sinon par Nelder–Mead avec pénalités (optimum local). Jamais de panique,
    /// quel que soit le modèle ; un modèle incorrect donne
    /// [`SolverStatus::InvalidModel`].
    pub fn solve(&mut self, model: &SolverModel) -> SolverResult {
        let mut res = SolverResult {
            status: SolverStatus::InvalidModel,
            objective: f64::NAN,
            values: Vec::new(),
            original: Vec::new(),
            linear: false,
            evaluations: 0,
            sensitivity: None,
            detail: String::new(),
        };
        let invalide = |mut r: SolverResult, d: String| {
            r.detail = d;
            r
        };
        let s = model.sheet;
        if s >= self.sheets.len() {
            return invalide(res, "feuille introuvable".into());
        }
        if !is_formula(self.input(s, model.objective)) {
            return invalide(
                res,
                format!(
                    "la cellule objectif {} doit contenir une formule",
                    nom(model.objective)
                ),
            );
        }
        if let SolverGoal::Value(v) = model.goal
            && !v.is_finite()
        {
            return invalide(res, "la valeur à atteindre doit être un nombre".into());
        }
        // Variables.
        let mut vars: Vec<CellRef> = Vec::new();
        for r in &model.variables {
            if r.area() > MAX_SOLVER_VARIABLES as u64 * 4 {
                return invalide(
                    res,
                    format!("{MAX_SOLVER_VARIABLES} cellules variables au plus"),
                );
            }
            for c in r.iter() {
                if !vars.contains(&c) {
                    vars.push(c);
                }
            }
        }
        if vars.is_empty() {
            return invalide(res, "aucune cellule variable".into());
        }
        if vars.len() > MAX_SOLVER_VARIABLES {
            return invalide(
                res,
                format!("{MAX_SOLVER_VARIABLES} cellules variables au plus"),
            );
        }
        if let Some(c) = vars.iter().find(|c| is_formula(self.input(s, **c))) {
            return invalide(
                res,
                format!("la cellule variable {} contient une formule", nom(*c)),
            );
        }
        // Contraintes développées.
        let mut lignes: Vec<Ligne> = Vec::new();
        let mut entiers: Vec<usize> = Vec::new();
        let mut binaires: Vec<usize> = Vec::new();
        for k in &model.constraints {
            if k.cells.area() > MAX_SOLVER_CONSTRAINTS as u64 {
                return invalide(res, format!("{MAX_SOLVER_CONSTRAINTS} contraintes au plus"));
            }
            for (i, c) in k.cells.iter().enumerate() {
                match k.kind {
                    ConstraintKind::Integer | ConstraintKind::Binary => {
                        let Some(j) = vars.iter().position(|v| *v == c) else {
                            return invalide(
                                res,
                                format!("{} n'est pas une cellule variable", nom(c)),
                            );
                        };
                        let liste = if k.kind == ConstraintKind::Integer {
                            &mut entiers
                        } else {
                            &mut binaires
                        };
                        if !liste.contains(&j) {
                            liste.push(j);
                        }
                    }
                    _ => {
                        let (rhs_cell, rhs) = match k.rhs {
                            ConstraintRhs::Number(v) if v.is_finite() => (None, v),
                            ConstraintRhs::Number(_) => {
                                return invalide(
                                    res,
                                    "un second membre doit être un nombre".into(),
                                );
                            }
                            ConstraintRhs::Cells(r) => {
                                let cible = if r.area() == 1 {
                                    r.start
                                } else if r.rows() == k.cells.rows() && r.cols() == k.cells.cols() {
                                    let dr = c.row - k.cells.start.row;
                                    let dc = c.col - k.cells.start.col;
                                    CellRef::new(r.start.row + dr, r.start.col + dc)
                                } else {
                                    return invalide(
                                        res,
                                        format!(
                                            "{} et {} n'ont pas la même taille",
                                            k.cells.name(),
                                            r.name()
                                        ),
                                    );
                                };
                                (Some(cible), 0.0)
                            }
                        };
                        let _ = i;
                        lignes.push(Ligne {
                            cell: c,
                            kind: k.kind,
                            rhs_cell,
                            rhs,
                        });
                    }
                }
            }
        }
        if lignes.len() > MAX_SOLVER_CONSTRAINTS {
            return invalide(res, format!("{MAX_SOLVER_CONSTRAINTS} contraintes au plus"));
        }
        res.original = vars
            .iter()
            .map(|c| (*c, self.input(s, *c).to_string()))
            .collect();
        let x0: Vec<f64> = vars
            .iter()
            .map(|c| match self.value(s, *c) {
                Value::Number(n) if n.is_finite() => n,
                _ => 0.0,
            })
            .collect();
        // Sorties : objectif, puis pour chaque contrainte sa cellule et son second membre.
        let mut sorties = vec![model.objective];
        for l in &lignes {
            sorties.push(l.cell);
            sorties.push(l.rhs_cell.unwrap_or(l.cell));
        }
        let original = res.original.clone();
        let mut sonde = Sonde {
            wb: self,
            sheet: s,
            vars: vars.clone(),
            sorties,
            evaluations: 0,
        };
        // Fonctions g_i(x) = membre gauche − second membre, objectif f(x).
        let lire = |v: &[Option<f64>]| -> Option<(f64, Vec<f64>)> {
            let f = v.first().copied().flatten()?;
            let mut g = Vec::with_capacity(lignes.len());
            for (k, l) in lignes.iter().enumerate() {
                let gauche = v.get(1 + 2 * k).copied().flatten()?;
                let droite = match l.rhs_cell {
                    Some(_) => v.get(2 + 2 * k).copied().flatten()?,
                    None => l.rhs,
                };
                g.push(gauche - droite);
            }
            Some((f, g))
        };
        let lineaire = match model.method {
            SolverMethod::NonLinear => None,
            _ => sonder_lineaire(&mut sonde, &x0, &lire),
        };
        if model.method == SolverMethod::Linear && lineaire.is_none() {
            restaurer(&mut sonde, &original);
            res.evaluations = sonde.evaluations;
            return invalide(
                res,
                "le modèle n'est pas linéaire (choisir la méthode non linéaire)".into(),
            );
        }
        let mut res = match lineaire {
            Some(modele) => resoudre_lineaire(
                &mut sonde, model, &vars, &lignes, &entiers, &binaires, &modele, res,
            ),
            None => resoudre_non_lineaire(
                &mut sonde, model, &x0, &lignes, &entiers, &binaires, &lire, res,
            ),
        };
        if !res.is_success() {
            restaurer(&mut sonde, &original);
        } else {
            let x: Vec<f64> = res.values.iter().map(|v| v.1).collect();
            let v = sonde.evaluer(&x);
            res.objective = v.first().copied().flatten().unwrap_or(f64::NAN);
        }
        res.evaluations = sonde.evaluations;
        res
    }
}

fn restaurer(sonde: &mut Sonde<'_>, original: &[(CellRef, String)]) {
    let s = sonde.sheet;
    sonde.wb.restore_inputs(s, original);
}

/// Lecture des sorties d'un recalcul : objectif et membres g_i(x) des contraintes.
type Lecture<'a> = &'a dyn Fn(&[Option<f64>]) -> Option<(f64, Vec<f64>)>;

/// Modèle linéaire sondé : f(x) = c·x + d, g_i(x) = a_i·x + e_i.
struct Lineaire {
    c: Vec<f64>,
    d: f64,
    a: Vec<Vec<f64>>,
    e: Vec<f64>,
}

/// Sonde la linéarité autour de `x0` ; `None` si le modèle ne l'est pas (ou
/// donne des erreurs).
fn sonder_lineaire(sonde: &mut Sonde<'_>, x0: &[f64], lire: Lecture<'_>) -> Option<Lineaire> {
    let n = x0.len();
    let (f0, g0) = lire(&sonde.evaluer(x0))?;
    let m = g0.len();
    let mut c = vec![0.0; n];
    let mut a = vec![vec![0.0; n]; m];
    for j in 0..n {
        let mut x = x0.to_vec();
        x[j] += 1.0;
        let (f1, g1) = lire(&sonde.evaluer(&x))?;
        c[j] = f1 - f0;
        for i in 0..m {
            a[i][j] = g1[i] - g0[i];
        }
    }
    let d = f0 - c.iter().zip(x0).map(|(c, x)| c * x).sum::<f64>();
    let e: Vec<f64> = (0..m)
        .map(|i| g0[i] - a[i].iter().zip(x0).map(|(a, x)| a * x).sum::<f64>())
        .collect();
    // Vérification en trois points « au hasard » (déterministes).
    let mut graine = 0x9E37_79B9_7F4A_7C15u64;
    for essai in 0..3 {
        let x: Vec<f64> = x0
            .iter()
            .map(|v| {
                graine ^= graine << 13;
                graine ^= graine >> 7;
                graine ^= graine << 17;
                let u = (graine % 10_000) as f64 / 10_000.0;
                v + (u * 9.0 - 3.7) * (1.0 + essai as f64) + 0.37
            })
            .collect();
        let (f, g) = lire(&sonde.evaluer(&x))?;
        let proche = |reel: f64, coef: &[f64], cst: f64| {
            let termes: f64 = coef.iter().zip(&x).map(|(c, x)| (c * x).abs()).sum();
            let prevu = cst + coef.iter().zip(&x).map(|(c, x)| c * x).sum::<f64>();
            (reel - prevu).abs() <= 1e-7 * (1.0 + reel.abs() + termes + cst.abs())
        };
        if !proche(f, &c, d) {
            return None;
        }
        for i in 0..m {
            if !proche(g[i], &a[i], e[i]) {
                return None;
            }
        }
    }
    Some(Lineaire { c, d, a, e })
}

#[allow(clippy::too_many_arguments)]
fn resoudre_lineaire(
    sonde: &mut Sonde<'_>,
    model: &SolverModel,
    vars: &[CellRef],
    lignes: &[Ligne],
    entiers: &[usize],
    binaires: &[usize],
    lin: &Lineaire,
    mut res: SolverResult,
) -> SolverResult {
    res.linear = true;
    let n = vars.len();
    // Variables libres : x = x⁺ − x⁻ (colonnes n..2n).
    let libres = !model.non_negative;
    let ncol = if libres { 2 * n } else { n };
    let etendre = |coef: &[f64]| -> Vec<f64> {
        let mut v = coef.to_vec();
        if libres {
            v.extend(coef.iter().map(|c| -c));
        }
        v
    };
    let signe = match model.goal {
        SolverGoal::Minimize => -1.0,
        _ => 1.0,
    };
    let mut lp = Lp {
        c: match model.goal {
            SolverGoal::Value(_) => vec![0.0; ncol],
            _ => etendre(&lin.c.iter().map(|c| signe * c).collect::<Vec<_>>()),
        },
        rows: Vec::new(),
    };
    for (i, l) in lignes.iter().enumerate() {
        let sens = match l.kind {
            ConstraintKind::LessEq => Sens::Le,
            ConstraintKind::GreaterEq => Sens::Ge,
            _ => Sens::Eq,
        };
        lp.rows.push((etendre(&lin.a[i]), sens, -lin.e[i]));
    }
    if let SolverGoal::Value(v) = model.goal {
        lp.rows.push((etendre(&lin.c), Sens::Eq, v - lin.d));
    }
    let mut a_entier: Vec<Vec<f64>> = Vec::new();
    for &j in entiers.iter().chain(binaires) {
        let mut u = vec![0.0; ncol];
        u[j] = 1.0;
        if libres {
            u[n + j] = -1.0;
        }
        if binaires.contains(&j) {
            lp.rows.push((u.clone(), Sens::Le, 1.0));
            lp.rows.push((u.clone(), Sens::Ge, 0.0));
        }
        if !a_entier.contains(&u) {
            a_entier.push(u);
        }
    }
    let sol = if a_entier.is_empty() {
        lp.solve(50_000)
    } else {
        branch_and_bound(&lp, &a_entier, model.max_nodes)
    };
    res.status = match sol.issue {
        LpIssue::Optimal => SolverStatus::Optimal,
        LpIssue::Infeasible => SolverStatus::Infeasible,
        LpIssue::Unbounded => SolverStatus::Unbounded,
        LpIssue::Limit => {
            if sol.x.iter().any(|v| *v != 0.0) || sol.objective != 0.0 {
                SolverStatus::IterationLimit
            } else {
                SolverStatus::Infeasible
            }
        }
    };
    let x: Vec<f64> = (0..n)
        .map(|j| {
            let v = sol.x.get(j).copied().unwrap_or(0.0)
                - if libres {
                    sol.x.get(n + j).copied().unwrap_or(0.0)
                } else {
                    0.0
                };
            // Nettoyage des résidus d'arrondi (1e-12 → 0, 2,9999999999 → 3).
            let r = v.round();
            if (v - r).abs() <= 1e-9 * (1.0 + v.abs()) {
                r
            } else {
                v
            }
        })
        .collect();
    res.values = vars.iter().copied().zip(x.iter().copied()).collect();
    let sensibilite = res.status == SolverStatus::Optimal
        && a_entier.is_empty()
        && !libres
        && !matches!(model.goal, SolverGoal::Value(_));
    if sensibilite {
        // Valeurs finales des contraintes : g_i(x) + second membre.
        let valeurs = sonde.evaluer(&x);
        res.sensitivity = Some(Sensitivity {
            variables: (0..n)
                .map(|j| {
                    let (up, down) = sol.cost_range[j];
                    let (up, down) = if signe < 0.0 { (down, up) } else { (up, down) };
                    VariableSensitivity {
                        cell: vars[j],
                        value: x[j],
                        reduced_cost: signe * sol.reduced[j],
                        objective_coefficient: lin.c[j],
                        allowable_increase: up,
                        allowable_decrease: down,
                    }
                })
                .collect(),
            constraints: lignes
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let rhs = match l.rhs_cell {
                        Some(_) => valeurs.get(2 + 2 * i).copied().flatten().unwrap_or(0.0),
                        None => l.rhs,
                    };
                    ConstraintSensitivity {
                        cell: l.cell,
                        kind: l.kind,
                        value: valeurs
                            .get(1 + 2 * i)
                            .copied()
                            .flatten()
                            .unwrap_or(f64::NAN),
                        shadow_price: signe * sol.duals[i],
                        rhs,
                        allowable_increase: sol.rhs_range[i].0,
                        allowable_decrease: sol.rhs_range[i].1,
                    }
                })
                .collect(),
        });
    }
    res
}

#[allow(clippy::too_many_arguments)]
fn resoudre_non_lineaire(
    sonde: &mut Sonde<'_>,
    model: &SolverModel,
    x0: &[f64],
    lignes: &[Ligne],
    entiers: &[usize],
    binaires: &[usize],
    lire: Lecture<'_>,
    mut res: SolverResult,
) -> SolverResult {
    let n = x0.len();
    let budget = model.max_evaluations.clamp(50, 1_000_000);
    let bornes = |x: &[f64]| -> Vec<f64> {
        x.iter()
            .enumerate()
            .map(|(j, v)| {
                let mut v = if v.is_finite() { *v } else { 0.0 };
                if model.non_negative || binaires.contains(&j) {
                    v = v.max(0.0);
                }
                if binaires.contains(&j) {
                    v = v.min(1.0);
                }
                v
            })
            .collect()
    };
    let violation = |g: &[f64]| -> f64 {
        lignes
            .iter()
            .zip(g)
            .map(|(l, g)| match l.kind {
                ConstraintKind::LessEq => g.max(0.0),
                ConstraintKind::GreaterEq => (-g).max(0.0),
                _ => g.abs(),
            })
            .map(|v| v * v)
            .sum()
    };
    let critere = |f: f64| -> f64 {
        match model.goal {
            SolverGoal::Maximize => -f,
            SolverGoal::Minimize => f,
            SolverGoal::Value(v) => (f - v) * (f - v),
        }
    };
    let depart = bornes(x0);
    let echelle = match lire(&sonde.evaluer(&depart)) {
        Some((f, _)) => 1.0 + critere(f).abs(),
        None => 1.0,
    };
    let mut x = depart;
    let mut convergee = false;
    let mut meilleur: Option<(Vec<f64>, f64, f64)> = None; // (x, critère, violation)
    let mut epuise = false;
    for mu in [1e2, 1e4, 1e6, 1e8, 1e10] {
        let reste = budget.saturating_sub(sonde.evaluations);
        if reste < 10 {
            epuise = true;
            break;
        }
        let mut cout = |p: &[f64]| -> f64 {
            let q = bornes(p);
            let sortie_bornes: f64 = p.iter().zip(&q).map(|(a, b)| (a - b) * (a - b)).sum();
            match lire(&sonde.evaluer(&q)) {
                Some((f, g)) => {
                    let v = violation(&g);
                    let c = critere(f);
                    if meilleur
                        .as_ref()
                        .is_none_or(|(_, bc, bv)| (v < bv - 1e-12) || (v <= bv + 1e-12 && c < *bc))
                    {
                        meilleur = Some((q.clone(), c, v));
                    }
                    c / echelle + mu * (v + sortie_bornes)
                }
                None => f64::INFINITY,
            }
        };
        let pas: Vec<f64> = x.iter().map(|v| (v.abs() * 0.1).max(1.0)).collect();
        let r = nelder_mead(&mut cout, &x, &pas, reste.min(budget / 3 + 10), 1e-12);
        x = bornes(&r.x);
        convergee = r.converged;
        if !r.converged && sonde.evaluations >= budget {
            epuise = true;
            break;
        }
        if meilleur.as_ref().is_some_and(|m| m.2 <= 1e-14) && r.converged {
            break;
        }
    }
    let Some((mut bx, _, _)) = meilleur else {
        res.status = SolverStatus::Infeasible;
        res.detail = "la cellule objectif ou une contrainte donne une erreur".into();
        return res;
    };
    // Entiers : arrondi puis recherche locale (±1).
    let tous_entiers: Vec<usize> = entiers.iter().chain(binaires).copied().collect();
    let evaluer_point = |x: &[f64], sonde: &mut Sonde<'_>| -> Option<(f64, f64)> {
        let (f, g) = lire(&sonde.evaluer(x))?;
        Some((critere(f), violation(&g)))
    };
    if !tous_entiers.is_empty() {
        for &j in &tous_entiers {
            bx[j] = bx[j].round();
        }
        bx = bornes(&bx);
        let mut courant = evaluer_point(&bx, sonde);
        for _ in 0..50 {
            let mut ameliore = false;
            for &j in &tous_entiers {
                for d in [1.0, -1.0] {
                    let mut y = bx.clone();
                    y[j] += d;
                    let y = bornes(&y);
                    if y == bx {
                        continue;
                    }
                    let v = evaluer_point(&y, sonde);
                    let mieux = match (v, courant) {
                        (Some((c, v)), Some((bc, bv))) => {
                            v < bv - 1e-12 || (v <= bv + 1e-12 && c < bc - 1e-12)
                        }
                        (Some(_), None) => true,
                        _ => false,
                    };
                    if mieux {
                        bx = y;
                        courant = v;
                        ameliore = true;
                    }
                }
            }
            if !ameliore || sonde.evaluations > budget * 2 {
                break;
            }
        }
    }
    let _ = n;
    let fin = evaluer_point(&bx, sonde);
    let faisable = fin.is_some_and(|(_, v)| {
        let echelle_rhs = 1.0 + lignes.iter().map(|l| l.rhs.abs()).fold(0.0, f64::max);
        v.sqrt() <= 1e-6 * echelle_rhs
    });
    let cible_atteinte = match model.goal {
        SolverGoal::Value(v) => fin.is_some_and(|(c, _)| c.sqrt() <= 1e-6 * (1.0 + v.abs())),
        _ => true,
    };
    res.values = sonde.vars.iter().copied().zip(bx.iter().copied()).collect();
    res.status = if !faisable || !cible_atteinte {
        SolverStatus::Infeasible
    } else if epuise && !convergee {
        SolverStatus::IterationLimit
    } else {
        SolverStatus::LocalOptimum
    };
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wb(cells: &[(&str, &str)]) -> Workbook {
        let mut w = Workbook::new();
        for (c, v) in cells {
            w.set_input(0, CellRef::parse(c).unwrap(), v);
        }
        w
    }

    fn at(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    #[test]
    fn saisie_relue() {
        for x in [0.0, -0.0, 1.5, -3.25, 1e-9, 123456789.125, 1e20, -7e-300] {
            let s = saisie_nombre(x);
            let (v, _) = crate::format::parse_literal(&s);
            assert_eq!(v, Value::Number(if x == 0.0 { 0.0 } else { x }), "{s}");
        }
    }

    #[test]
    fn valeur_cible_simple() {
        // Mensualité : VPM(5 %/12 ; 240 ; B1) = −1000 → capital.
        let mut w = wb(&[("B1", "100000"), ("B2", "=VPM(5%/12;240;B1)")]);
        let r = w.goal_seek(0, at("B2"), -1000.0, at("B1")).unwrap();
        assert!((r.value - 151525.31).abs() < 0.01, "{r:?}");
        assert!((w.value(0, at("B2")).as_number().unwrap() + 1000.0).abs() < 1e-6);
        // Racine carrée par x² = 2.
        let mut w = wb(&[("A1", "1"), ("A2", "=A1*A1")]);
        let r = w.goal_seek(0, at("A2"), 2.0, at("A1")).unwrap();
        assert!((r.value.abs() - 2f64.sqrt()).abs() < 1e-7, "{r:?}");
    }

    #[test]
    fn valeur_cible_echecs() {
        let mut w = wb(&[
            ("A1", "5"),
            ("A2", "=A1*A1"),
            ("A3", "=2+3"),
            ("A4", "texte"),
        ]);
        assert_eq!(
            w.goal_seek(0, at("A1"), 1.0, at("A2")),
            Err(GoalSeekError::NotAFormula)
        );
        assert_eq!(
            w.goal_seek(0, at("A2"), 1.0, at("A3")),
            Err(GoalSeekError::ChangingIsFormula)
        );
        assert_eq!(
            w.goal_seek(0, at("A3"), 1.0, at("A1")),
            Err(GoalSeekError::NoDependency)
        );
        // x² = −4 : pas de solution, saisie d'origine remise.
        let e = w.goal_seek(0, at("A2"), -4.0, at("A1")).unwrap_err();
        assert!(matches!(e, GoalSeekError::NoConvergence { .. }), "{e:?}");
        assert_eq!(w.input(0, at("A1")), "5");
        assert!(
            e.message_in(Lang::En).starts_with("No solution found"),
            "{}",
            e.message_in(Lang::En)
        );
        assert_eq!(
            w.goal_seek(0, at("A2"), f64::NAN, at("A1")),
            Err(GoalSeekError::InvalidTarget)
        );
        assert_eq!(
            w.goal_seek(9, at("A2"), 1.0, at("A1")),
            Err(GoalSeekError::InvalidCell)
        );
        let mut w = wb(&[("A1", "1"), ("A2", "=1/(A1-A1)")]);
        assert_eq!(
            w.goal_seek(0, at("A2"), 1.0, at("A1")),
            Err(GoalSeekError::NotNumeric(Some(CalcError::Div0)))
        );
    }

    #[test]
    fn valeur_cible_discontinue() {
        // ARRONDI en marches : on atteint exactement une marche.
        let mut w = wb(&[("A1", "0"), ("A2", "=ARRONDI(A1;0)*10")]);
        let r = w.goal_seek(0, at("A2"), 30.0, at("A1")).unwrap();
        assert_eq!(r.result, 30.0);
    }

    /// Production : max 3x + 5y ; x ≤ 4 ; 2y ≤ 12 ; 3x + 2y ≤ 18.
    fn production() -> (Workbook, SolverModel) {
        let w = wb(&[
            ("A1", "0"),
            ("A2", "0"),
            ("B1", "=3*A1+5*A2"),
            ("C1", "=A1"),
            ("C2", "=2*A2"),
            ("C3", "=3*A1+2*A2"),
            ("D1", "4"),
            ("D2", "12"),
            ("D3", "18"),
        ]);
        let m = SolverModel::new(
            0,
            at("B1"),
            SolverGoal::Maximize,
            Range::parse("A1:A2").unwrap(),
        )
        .with(
            Range::parse("C1:C3").unwrap(),
            ConstraintKind::LessEq,
            ConstraintRhs::Cells(Range::parse("D1:D3").unwrap()),
        );
        (w, m)
    }

    #[test]
    fn solveur_lineaire_et_sensibilite() {
        let (mut w, m) = production();
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::Optimal, "{}", r.message());
        assert!(r.linear);
        assert_eq!(r.values, vec![(at("A1"), 2.0), (at("A2"), 6.0)]);
        assert_eq!(r.objective, 36.0);
        assert_eq!(w.value(0, at("B1")), Value::Number(36.0));
        let s = r.sensitivity.unwrap();
        let prix: Vec<f64> = s.constraints.iter().map(|c| c.shadow_price).collect();
        assert!(
            (prix[0] - 0.0).abs() < 1e-9
                && (prix[1] - 1.5).abs() < 1e-9
                && (prix[2] - 1.0).abs() < 1e-9,
            "{prix:?}"
        );
        assert_eq!(s.constraints[2].value, 18.0);
        assert_eq!(s.variables[0].objective_coefficient, 3.0);
        assert!((s.variables[0].allowable_increase - 4.5).abs() < 1e-9);
        // Minimisation : min 3x + 5y avec x + y ≥ 2 → (2, 0), coût 6.
        let mut w = wb(&[
            ("A1", "1"),
            ("A2", "1"),
            ("B1", "=3*A1+5*A2"),
            ("C1", "=A1+A2"),
        ]);
        let m = SolverModel::new(
            0,
            at("B1"),
            SolverGoal::Minimize,
            Range::parse("A1:A2").unwrap(),
        )
        .with(
            Range::cell(at("C1")),
            ConstraintKind::GreaterEq,
            ConstraintRhs::Number(2.0),
        );
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::Optimal);
        assert_eq!(r.objective, 6.0);
        let s = r.sensitivity.unwrap();
        assert!((s.constraints[0].shadow_price - 3.0).abs() < 1e-9, "{s:?}");
        assert!((s.variables[1].reduced_cost - 2.0).abs() < 1e-9, "{s:?}");
    }

    #[test]
    fn solveur_valeur_entiers_infaisable_non_borne() {
        // Valeur visée.
        let (mut w, mut m) = production();
        m.goal = SolverGoal::Value(20.0);
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::Optimal);
        assert!((r.objective - 20.0).abs() < 1e-9);
        // Entiers : max x + y ; 2x + 2y ≤ 7 → 3.
        let mut w = wb(&[
            ("A1", "0"),
            ("A2", "0"),
            ("B1", "=A1+A2"),
            ("C1", "=2*A1+2*A2"),
        ]);
        let m = SolverModel::new(
            0,
            at("B1"),
            SolverGoal::Maximize,
            Range::parse("A1:A2").unwrap(),
        )
        .with(
            Range::cell(at("C1")),
            ConstraintKind::LessEq,
            ConstraintRhs::Number(7.0),
        )
        .with(
            Range::parse("A1:A2").unwrap(),
            ConstraintKind::Integer,
            ConstraintRhs::Number(0.0),
        );
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::Optimal);
        assert_eq!(r.objective, 3.0);
        assert!(r.sensitivity.is_none());
        // Infaisable : x ≥ 5 et x ≤ 2 ; les valeurs d'origine reviennent.
        let mut w = wb(&[("A1", "1"), ("B1", "=A1")]);
        let m = SolverModel::new(0, at("B1"), SolverGoal::Maximize, Range::cell(at("A1")))
            .with(
                Range::cell(at("B1")),
                ConstraintKind::GreaterEq,
                ConstraintRhs::Number(5.0),
            )
            .with(
                Range::cell(at("B1")),
                ConstraintKind::LessEq,
                ConstraintRhs::Number(2.0),
            );
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::Infeasible);
        assert_eq!(w.input(0, at("A1")), "1");
        assert!(
            r.message_in(Lang::De).contains("Solver"),
            "{}",
            r.message_in(Lang::De)
        );
        // Non borné.
        let mut w = wb(&[("A1", "1"), ("B1", "=2*A1")]);
        let m = SolverModel::new(0, at("B1"), SolverGoal::Maximize, Range::cell(at("A1")));
        assert_eq!(w.solve(&m).status, SolverStatus::Unbounded);
        // Variables libres : min (x − 3) avec x ≥ −10 → x = −10.
        let mut w = wb(&[("A1", "0"), ("B1", "=A1-3")]);
        let mut m = SolverModel::new(0, at("B1"), SolverGoal::Minimize, Range::cell(at("A1")))
            .with(
                Range::cell(at("A1")),
                ConstraintKind::GreaterEq,
                ConstraintRhs::Number(-10.0),
            );
        m.non_negative = false;
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::Optimal);
        assert_eq!(r.values[0].1, -10.0);
    }

    #[test]
    fn solveur_non_lineaire() {
        // min (x − 2)² + (y + 1)² + 3, y libre → (2, −1).
        let mut w = wb(&[("A1", "0"), ("A2", "0"), ("B1", "=(A1-2)^2+(A2+1)^2+3")]);
        let mut m = SolverModel::new(
            0,
            at("B1"),
            SolverGoal::Minimize,
            Range::parse("A1:A2").unwrap(),
        );
        m.non_negative = false;
        let r = w.solve(&m);
        assert!(!r.linear);
        assert_eq!(r.status, SolverStatus::LocalOptimum, "{}", r.message());
        assert!(
            (r.values[0].1 - 2.0).abs() < 1e-3 && (r.values[1].1 + 1.0).abs() < 1e-3,
            "{r:?}"
        );
        // Avec contrainte : max x·y sous x + y ≤ 10 → (5, 5), 25.
        let mut w = wb(&[("A1", "1"), ("A2", "1"), ("B1", "=A1*A2"), ("C1", "=A1+A2")]);
        let m = SolverModel::new(
            0,
            at("B1"),
            SolverGoal::Maximize,
            Range::parse("A1:A2").unwrap(),
        )
        .with(
            Range::cell(at("C1")),
            ConstraintKind::LessEq,
            ConstraintRhs::Number(10.0),
        );
        let r = w.solve(&m);
        assert_eq!(r.status, SolverStatus::LocalOptimum, "{}", r.message());
        assert!((r.objective - 25.0).abs() < 1e-3, "{r:?}");
        // Méthode linéaire imposée sur un modèle non linéaire : refus.
        let mut m2 = m.clone();
        m2.method = SolverMethod::Linear;
        let r = w.solve(&m2);
        assert_eq!(r.status, SolverStatus::InvalidModel);
        assert!(r.message().contains("pas linéaire"));
    }

    #[test]
    fn modeles_incorrects_sans_panique() {
        let mut w = wb(&[("A1", "1"), ("A2", "=A1"), ("B1", "=A1*2")]);
        let cas = [
            SolverModel::new(0, at("A1"), SolverGoal::Maximize, Range::cell(at("A1"))),
            SolverModel::new(0, at("B1"), SolverGoal::Maximize, Range::cell(at("A2"))),
            SolverModel::new(5, at("B1"), SolverGoal::Maximize, Range::cell(at("A1"))),
            SolverModel::new(
                0,
                at("B1"),
                SolverGoal::Value(f64::INFINITY),
                Range::cell(at("A1")),
            ),
            SolverModel::new(
                0,
                at("B1"),
                SolverGoal::Maximize,
                Range::parse("A1:Z100").unwrap(),
            ),
            SolverModel::new(0, at("B1"), SolverGoal::Maximize, Range::cell(at("A1"))).with(
                Range::cell(at("C9")),
                ConstraintKind::Integer,
                ConstraintRhs::Number(0.0),
            ),
            SolverModel::new(0, at("B1"), SolverGoal::Maximize, Range::cell(at("A1"))).with(
                Range::parse("B1:B2").unwrap(),
                ConstraintKind::LessEq,
                ConstraintRhs::Cells(Range::parse("C1:C3").unwrap()),
            ),
        ];
        for m in cas {
            let r = w.solve(&m);
            assert_eq!(r.status, SolverStatus::InvalidModel, "{m:?}");
            assert!(!r.detail.is_empty());
            for l in Lang::ALL {
                assert!(!r.message_in(l).is_empty());
            }
        }
        // Objectif en erreur : non linéaire, aucune solution, rien ne change.
        let mut w = wb(&[("A1", "1"), ("B1", "=1/(A1-A1)")]);
        let m = SolverModel::new(0, at("B1"), SolverGoal::Maximize, Range::cell(at("A1")));
        let r = w.solve(&m);
        assert!(!r.is_success());
        assert_eq!(w.input(0, at("A1")), "1");
    }

    /// Modèles linéaires tirés au hasard : la solution du simplexe respecte les
    /// contraintes et n'est jamais battue par des points faisables aléatoires.
    #[test]
    fn proprietes_lineaires() {
        let mut graine = 7u64;
        let mut alea = || {
            graine ^= graine << 13;
            graine ^= graine >> 7;
            graine ^= graine << 17;
            graine
        };
        for _ in 0..25 {
            let c1 = (alea() % 9) as f64 + 1.0;
            let c2 = (alea() % 9) as f64 + 1.0;
            let a: Vec<(f64, f64, f64)> = (0..3)
                .map(|_| {
                    (
                        (alea() % 5) as f64 + 1.0,
                        (alea() % 5) as f64 + 1.0,
                        (alea() % 40) as f64 + 5.0,
                    )
                })
                .collect();
            let mut cells = vec![
                ("A1".to_string(), "0".to_string()),
                ("A2".to_string(), "0".to_string()),
                ("B1".to_string(), format!("={c1}*A1+{c2}*A2")),
            ];
            for (i, (p, q, b)) in a.iter().enumerate() {
                cells.push((format!("C{}", i + 1), format!("={p}*A1+{q}*A2")));
                cells.push((format!("D{}", i + 1), b.to_string()));
            }
            let refs: Vec<(&str, &str)> = cells
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str()))
                .collect();
            let mut w = wb(&refs);
            let m = SolverModel::new(
                0,
                at("B1"),
                SolverGoal::Maximize,
                Range::parse("A1:A2").unwrap(),
            )
            .with(
                Range::parse("C1:C3").unwrap(),
                ConstraintKind::LessEq,
                ConstraintRhs::Cells(Range::parse("D1:D3").unwrap()),
            );
            let r = w.solve(&m);
            assert_eq!(r.status, SolverStatus::Optimal);
            let (x, y) = (r.values[0].1, r.values[1].1);
            for (p, q, b) in &a {
                assert!(p * x + q * y <= b + 1e-7);
            }
            for _ in 0..200 {
                let u = (alea() % 1000) as f64 / 25.0;
                let v = (alea() % 1000) as f64 / 25.0;
                if a.iter().all(|(p, q, b)| p * u + q * v <= *b) {
                    assert!(c1 * u + c2 * v <= r.objective + 1e-7);
                }
            }
        }
    }
}
