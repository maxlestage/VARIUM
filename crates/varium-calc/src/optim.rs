//! Optimisation numérique, sans dépendance : simplexe en deux phases (programmes
//! linéaires, avec analyse de sensibilité), séparation et évaluation (variables
//! entières) et Nelder–Mead (fonctions quelconques, sans dérivées).
//!
//! Ces algorithmes servent au Solveur et à la Valeur cible du classeur
//! ([`crate::solveur`]) et à l'ajustement des lissages exponentiels
//! ([`crate::prevision`]). Aucune entrée ne peut les faire paniquer : les
//! nombres non finis sont refusés ou remplacés, et chaque boucle est bornée.

// Algèbre linéaire : les indices sont la notation naturelle des formules.
#![allow(clippy::needless_range_loop)]

/// Sens d'une contrainte linéaire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sens {
    Le,
    Ge,
    Eq,
}

/// Un programme linéaire : maximiser `c·x` sous `a_i·x (≤, ≥, =) b_i`, `x ≥ 0`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lp {
    pub c: Vec<f64>,
    pub rows: Vec<(Vec<f64>, Sens, f64)>,
}

/// Issue d'un programme linéaire.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LpIssue {
    Optimal,
    Infeasible,
    Unbounded,
    Limit,
}

/// Solution d'un programme linéaire, avec la sensibilité (si optimale).
#[derive(Debug, Clone)]
pub(crate) struct LpSolution {
    pub issue: LpIssue,
    pub x: Vec<f64>,
    pub objective: f64,
    /// Coûts réduits des variables (gain de l'objectif par unité imposée).
    pub reduced: Vec<f64>,
    /// Prix duaux des contraintes (gain par unité de second membre).
    pub duals: Vec<f64>,
    /// Plages des seconds membres : (augmentation, diminution) admissibles.
    pub rhs_range: Vec<(f64, f64)>,
    /// Plages des coefficients de l'objectif : (augmentation, diminution).
    pub cost_range: Vec<(f64, f64)>,
    pub iterations: usize,
}

const EPS: f64 = 1e-9;

/// Tableau du simplexe : `m` lignes de contraintes, puis la ligne de l'objectif.
struct Tableau {
    t: Vec<Vec<f64>>,
    base: Vec<usize>,
    cols: usize,
}

impl Tableau {
    fn pivot(&mut self, r: usize, c: usize) {
        let p = self.t[r][c];
        if p.abs() < 1e-14 {
            return;
        }
        for v in self.t[r].iter_mut() {
            *v /= p;
        }
        let ligne = self.t[r].clone();
        for (i, row) in self.t.iter_mut().enumerate() {
            if i == r {
                continue;
            }
            let k = row[c];
            if k.abs() > 0.0 {
                for (v, l) in row.iter_mut().zip(&ligne) {
                    *v -= k * l;
                }
            }
        }
        self.base[r] = c;
    }

    /// Itère le simplexe sur la ligne d'objectif (dernière ligne, coûts réduits à
    /// minimiser : on entre une colonne de coût négatif). Règle de Bland (pas de
    /// cyclage). `permis` : colonnes autorisées à entrer.
    fn iterer(&mut self, permis: &dyn Fn(usize) -> bool, budget: &mut usize) -> LpIssue {
        let m = self.t.len() - 1;
        let rhs = self.cols;
        loop {
            if *budget == 0 {
                return LpIssue::Limit;
            }
            *budget -= 1;
            let obj = &self.t[m];
            let Some(c) = (0..self.cols).find(|&j| permis(j) && obj[j] < -EPS) else {
                return LpIssue::Optimal;
            };
            let mut best: Option<(usize, f64)> = None;
            for i in 0..m {
                let a = self.t[i][c];
                if a > EPS {
                    let ratio = self.t[i][rhs] / a;
                    match best {
                        Some((bi, br))
                            if ratio > br + 1e-12
                                || ((ratio - br).abs() <= 1e-12
                                    && self.base[i] > self.base[bi]) => {}
                        _ => best = Some((i, ratio)),
                    }
                }
            }
            match best {
                Some((r, _)) => self.pivot(r, c),
                None => return LpIssue::Unbounded,
            }
        }
    }
}

impl Lp {
    /// Résout le programme (simplexe en deux phases).
    pub(crate) fn solve(&self, max_iter: usize) -> LpSolution {
        let n = self.c.len();
        let m = self.rows.len();
        let echec = |issue: LpIssue, it: usize| LpSolution {
            issue,
            x: vec![0.0; n],
            objective: 0.0,
            reduced: vec![0.0; n],
            duals: vec![0.0; m],
            rhs_range: vec![(0.0, 0.0); m],
            cost_range: vec![(0.0, 0.0); n],
            iterations: it,
        };
        if self.c.iter().any(|v| !v.is_finite())
            || self
                .rows
                .iter()
                .any(|(a, _, b)| !b.is_finite() || a.len() != n || a.iter().any(|v| !v.is_finite()))
        {
            return echec(LpIssue::Infeasible, 0);
        }
        // Lignes normalisées (second membre positif) ; `signe` garde le retournement.
        let mut lignes: Vec<(Vec<f64>, Sens, f64, f64)> = Vec::with_capacity(m);
        for (a, s, b) in &self.rows {
            if *b < 0.0 {
                let s = match s {
                    Sens::Le => Sens::Ge,
                    Sens::Ge => Sens::Le,
                    Sens::Eq => Sens::Eq,
                };
                lignes.push((a.iter().map(|v| -v).collect(), s, -b, -1.0));
            } else {
                lignes.push((a.clone(), *s, *b, 1.0));
            }
        }
        // Colonnes : n structurelles, une d'écart par inégalité, une artificielle
        // par ligne ≥ ou =. `ident[i]` : la colonne qui vaut e_i au départ.
        let n_ecart = lignes.iter().filter(|l| l.1 != Sens::Eq).count();
        let n_art = lignes.iter().filter(|l| l.1 != Sens::Le).count();
        let cols = n + n_ecart + n_art;
        let mut t = vec![vec![0.0; cols + 1]; m + 1];
        let mut base = vec![0; m];
        let mut ident = vec![0; m];
        let mut ecart_de = vec![None; m];
        let (mut e, mut a) = (n, n + n_ecart);
        let mut artificielles = Vec::new();
        for (i, (coef, s, b, _)) in lignes.iter().enumerate() {
            t[i][..n].copy_from_slice(coef);
            t[i][cols] = *b;
            match s {
                Sens::Le => {
                    t[i][e] = 1.0;
                    base[i] = e;
                    ident[i] = e;
                    ecart_de[i] = Some(e);
                    e += 1;
                }
                Sens::Ge => {
                    t[i][e] = -1.0;
                    ecart_de[i] = Some(e);
                    e += 1;
                    t[i][a] = 1.0;
                    base[i] = a;
                    ident[i] = a;
                    artificielles.push(a);
                    a += 1;
                }
                Sens::Eq => {
                    t[i][a] = 1.0;
                    base[i] = a;
                    ident[i] = a;
                    artificielles.push(a);
                    a += 1;
                }
            }
        }
        let mut tab = Tableau { t, base, cols };
        let mut budget = max_iter.max(1);
        let est_art = |j: usize| j >= n + n_ecart;
        // Phase 1 : minimiser la somme des artificielles.
        if !artificielles.is_empty() {
            let mut obj = vec![0.0; cols + 1];
            for &j in &artificielles {
                obj[j] = 1.0;
            }
            for i in 0..m {
                if est_art(tab.base[i]) {
                    for (o, v) in obj.iter_mut().zip(&tab.t[i]) {
                        *o -= v;
                    }
                }
            }
            tab.t[m] = obj;
            match tab.iterer(&|_| true, &mut budget) {
                LpIssue::Optimal => {}
                LpIssue::Limit => return echec(LpIssue::Limit, max_iter),
                _ => return echec(LpIssue::Infeasible, max_iter - budget),
            }
            let echelle = 1.0 + lignes.iter().map(|l| l.2.abs()).fold(0.0, f64::max);
            if -tab.t[m][cols] > 1e-7 * echelle {
                return echec(LpIssue::Infeasible, max_iter - budget);
            }
            // Sortir de la base les artificielles restées à zéro.
            for i in 0..m {
                if est_art(tab.base[i])
                    && let Some(j) = (0..n + n_ecart).find(|&j| tab.t[i][j].abs() > 1e-9)
                {
                    tab.pivot(i, j);
                }
            }
        }
        // Phase 2 : maximiser c·x, soit minimiser −c·x.
        let mut obj = vec![0.0; cols + 1];
        for j in 0..n {
            obj[j] = -self.c[j];
        }
        for i in 0..m {
            let bj = tab.base[i];
            let cb = if bj < n { -self.c[bj] } else { 0.0 };
            if cb != 0.0 {
                for (o, v) in obj.iter_mut().zip(&tab.t[i]) {
                    *o -= cb * v;
                }
            }
        }
        tab.t[m] = obj;
        let issue = tab.iterer(&|j| !est_art(j), &mut budget);
        let iterations = max_iter - budget;
        if issue != LpIssue::Optimal {
            return echec(issue, iterations);
        }
        let mut x = vec![0.0; n];
        for i in 0..m {
            if tab.base[i] < n {
                x[tab.base[i]] = tab.t[i][cols].max(0.0);
            }
        }
        let objective: f64 = self.c.iter().zip(&x).map(|(c, x)| c * x).sum();
        // Sensibilité. B⁻¹ : colonne i = colonne de `ident[i]` dans le tableau.
        let binv = |k: usize, i: usize| tab.t[k][ident[i]];
        let cb: Vec<f64> = (0..m)
            .map(|k| {
                if tab.base[k] < n {
                    self.c[tab.base[k]]
                } else {
                    0.0
                }
            })
            .collect();
        let mut duals = vec![0.0; m];
        for (i, d) in duals.iter_mut().enumerate() {
            let y: f64 = (0..m).map(|k| cb[k] * binv(k, i)).sum();
            // Ligne retournée : le prix porte sur la contrainte d'origine.
            *d = y * lignes[i].3;
        }
        let mut reduced = vec![0.0; n];
        for (j, r) in reduced.iter_mut().enumerate() {
            let y_a: f64 = (0..m)
                .map(|i| duals[i] * lignes[i].3 * lignes[i].0[j])
                .sum();
            *r = self.c[j] - y_a;
            if r.abs() < 1e-10 {
                *r = 0.0;
            }
        }
        for d in &mut duals {
            if d.abs() < 1e-10 {
                *d = 0.0;
            }
        }
        // Plage des seconds membres : x_B + t·B⁻¹e_i ≥ 0.
        let mut rhs_range = vec![(f64::INFINITY, f64::INFINITY); m];
        for (i, rr) in rhs_range.iter_mut().enumerate() {
            let (mut up, mut down) = (f64::INFINITY, f64::INFINITY);
            for k in 0..m {
                let col = binv(k, i);
                let xb = tab.t[k][cols].max(0.0);
                if col > 1e-12 {
                    down = down.min(xb / col);
                } else if col < -1e-12 {
                    up = up.min(xb / -col);
                }
            }
            *rr = if lignes[i].3 < 0.0 {
                (down, up)
            } else {
                (up, down)
            };
        }
        // Plage des coefficients de l'objectif (maximisation).
        let mut cost_range = vec![(f64::INFINITY, f64::INFINITY); n];
        for j in 0..n {
            match (0..m).find(|&k| tab.base[k] == j) {
                None => {
                    // Hors base : on peut augmenter jusqu'à annuler le coût réduit.
                    cost_range[j] = (-reduced[j].min(0.0), f64::INFINITY);
                }
                Some(k) => {
                    let (mut up, mut down) = (f64::INFINITY, f64::INFINITY);
                    for l in 0..cols {
                        if est_art(l) || tab.base.contains(&l) {
                            continue;
                        }
                        let d = tab.t[m][l]; // ≥ 0 à l'optimum (minimisation de −c·x)
                        let a = tab.t[k][l];
                        if a > 1e-12 {
                            down = down.min(d / a);
                        } else if a < -1e-12 {
                            up = up.min(d / -a);
                        }
                    }
                    cost_range[j] = (up, down);
                }
            }
        }
        LpSolution {
            issue: LpIssue::Optimal,
            x,
            objective,
            reduced,
            duals,
            rhs_range,
            cost_range,
            iterations,
        }
    }
}

/// Séparation et évaluation : chaque combinaison `entieres[k]·x` (souvent une
/// seule variable) doit prendre une valeur entière. Renvoie la meilleure solution trouvée ; `Limit` si le
/// budget de nœuds est épuisé (la meilleure solution trouvée est alors gardée).
pub(crate) fn branch_and_bound(lp: &Lp, entieres: &[Vec<f64>], max_nodes: usize) -> LpSolution {
    let racine = lp.solve(10_000);
    if racine.issue != LpIssue::Optimal || entieres.is_empty() {
        return racine;
    }
    let mut meilleure: Option<LpSolution> = None;
    let mut pile: Vec<(Lp, LpSolution)> = vec![(lp.clone(), racine)];
    let mut noeuds = 0usize;
    let mut epuise = false;
    let mut iterations = 0;
    while let Some((p, sol)) = pile.pop() {
        noeuds += 1;
        iterations += sol.iterations;
        if noeuds > max_nodes {
            epuise = true;
            break;
        }
        if let Some(b) = &meilleure
            && sol.objective <= b.objective + 1e-9 * (1.0 + b.objective.abs())
        {
            continue;
        }
        // Variable la plus fractionnaire.
        let frac = entieres
            .iter()
            .filter_map(|a| {
                let v: f64 = a.iter().zip(&sol.x).map(|(a, x)| a * x).sum();
                let f = (v - v.round()).abs();
                (f > 1e-6).then_some((a, v, f))
            })
            .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
        let Some((a, v, _)) = frac else {
            let mut s = sol;
            // Une variable seule : arrondie (résidus du simplexe).
            for a in entieres {
                let unites: Vec<usize> = (0..a.len()).filter(|&j| a[j] != 0.0).collect();
                if let [j] = unites[..]
                    && a[j] == 1.0
                    && let Some(x) = s.x.get_mut(j)
                {
                    *x = x.round();
                }
            }
            meilleure = Some(s);
            continue;
        };
        for (sens, borne) in [(Sens::Ge, v.ceil()), (Sens::Le, v.floor())] {
            let mut q = p.clone();
            q.rows.push((a.clone(), sens, borne));
            let s = q.solve(10_000);
            if s.issue == LpIssue::Optimal {
                pile.push((q, s));
            }
        }
    }
    match meilleure {
        Some(mut s) => {
            s.issue = if epuise {
                LpIssue::Limit
            } else {
                LpIssue::Optimal
            };
            s.iterations = iterations;
            s
        }
        None => LpSolution {
            issue: if epuise {
                LpIssue::Limit
            } else {
                LpIssue::Infeasible
            },
            iterations,
            ..lp.solve(1)
        },
    }
}

/// Résultat de Nelder–Mead.
#[derive(Debug, Clone)]
pub(crate) struct NmResult {
    pub x: Vec<f64>,
    pub value: f64,
    #[cfg_attr(not(test), allow(dead_code))]
    pub evaluations: usize,
    pub converged: bool,
}

/// Minimise `f` par la méthode de Nelder–Mead depuis `x0`, avec un pas initial
/// `pas` par coordonnée. `f` peut renvoyer `NaN` ou l'infini (point refusé).
pub(crate) fn nelder_mead(
    f: &mut dyn FnMut(&[f64]) -> f64,
    x0: &[f64],
    pas: &[f64],
    max_eval: usize,
    tol: f64,
) -> NmResult {
    let n = x0.len();
    let mut evals = 0usize;
    let mut eval = |x: &[f64], evals: &mut usize| -> f64 {
        *evals += 1;
        let v = f(x);
        if v.is_nan() { f64::INFINITY } else { v }
    };
    if n == 0 {
        let v = eval(x0, &mut evals);
        return NmResult {
            x: Vec::new(),
            value: v,
            evaluations: evals,
            converged: true,
        };
    }
    let mut simplexe: Vec<(Vec<f64>, f64)> = Vec::with_capacity(n + 1);
    let v0 = eval(x0, &mut evals);
    simplexe.push((x0.to_vec(), v0));
    for i in 0..n {
        let mut x = x0.to_vec();
        let h = pas.get(i).copied().filter(|h| h.is_finite() && *h != 0.0);
        x[i] += h.unwrap_or(1.0);
        let v = eval(&x, &mut evals);
        simplexe.push((x, v));
    }
    let tri = |s: &mut Vec<(Vec<f64>, f64)>| {
        s.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    };
    let mut converged = false;
    while evals < max_eval {
        tri(&mut simplexe);
        let meilleur = simplexe[0].1;
        let pire = simplexe[n].1;
        let etendue = simplexe
            .iter()
            .skip(1)
            .flat_map(|(x, _)| x.iter().zip(&simplexe[0].0).map(|(a, b)| (a - b).abs()))
            .fold(0.0, f64::max);
        let echelle = 1.0 + simplexe[0].0.iter().map(|v| v.abs()).fold(0.0, f64::max);
        if (pire - meilleur).abs() <= tol * (1.0 + meilleur.abs()) && etendue <= 1e-7 * echelle {
            converged = true;
            break;
        }
        let mut centre = vec![0.0; n];
        for (x, _) in &simplexe[..n] {
            for (c, v) in centre.iter_mut().zip(x) {
                *c += v / n as f64;
            }
        }
        let point = |k: f64| -> Vec<f64> {
            centre
                .iter()
                .zip(&simplexe[n].0)
                .map(|(c, w)| c + k * (w - c))
                .collect()
        };
        let xr = point(-1.0);
        let fr = eval(&xr, &mut evals);
        if fr < simplexe[0].1 {
            let xe = point(-2.0);
            let fe = eval(&xe, &mut evals);
            simplexe[n] = if fe < fr { (xe, fe) } else { (xr, fr) };
        } else if fr < simplexe[n - 1].1 {
            simplexe[n] = (xr, fr);
        } else {
            let (xc, fc) = if fr < simplexe[n].1 {
                let x = point(-0.5);
                let v = eval(&x, &mut evals);
                (x, v)
            } else {
                let x = point(0.5);
                let v = eval(&x, &mut evals);
                (x, v)
            };
            if fc < simplexe[n].1.min(fr) {
                simplexe[n] = (xc, fc);
            } else {
                // Rétrécissement vers le meilleur point.
                let b = simplexe[0].0.clone();
                for (x, v) in simplexe.iter_mut().skip(1) {
                    for (xi, bi) in x.iter_mut().zip(&b) {
                        *xi = bi + 0.5 * (*xi - bi);
                    }
                    *v = eval(x, &mut evals);
                }
            }
        }
    }
    tri(&mut simplexe);
    let (x, value) = simplexe.swap_remove(0);
    NmResult {
        x,
        value,
        evaluations: evals,
        converged,
    }
}

/// Quantile de la loi normale centrée réduite (algorithme d'Acklam, précision
/// relative de 1e-9 environ). `p` est borné à ]0, 1[.
pub(crate) fn normal_quantile(p: f64) -> f64 {
    let p = if p.is_finite() {
        p.clamp(1e-300, 1.0 - 1e-16)
    } else {
        0.5
    };
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let bas = 0.02425;
    if p < bas {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - bas {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

/// Quantile de la loi de Student à `df` degrés de liberté (développement de
/// Cornish–Fisher, assez précis pour des intervalles de confiance).
pub(crate) fn student_quantile(p: f64, df: f64) -> f64 {
    let z = normal_quantile(p);
    if !df.is_finite() || df > 1e6 {
        return z;
    }
    let df = df.max(1.0);
    let z2 = z * z;
    let g1 = (z2 + 1.0) * z / 4.0;
    let g2 = ((5.0 * z2 + 16.0) * z2 + 3.0) * z / 96.0;
    let g3 = (((3.0 * z2 + 19.0) * z2 + 17.0) * z2 - 15.0) * z / 384.0;
    let g4 = ((((79.0 * z2 + 776.0) * z2 + 1482.0) * z2 - 1920.0) * z2 - 945.0) * z / 92160.0;
    z + g1 / df + g2 / df.powi(2) + g3 / df.powi(3) + g4 / df.powi(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * (1.0 + b.abs())
    }

    #[test]
    fn simplexe_classique() {
        // max 3x + 5y ; x ≤ 4 ; 2y ≤ 12 ; 3x + 2y ≤ 18 → (2, 6), 36.
        let lp = Lp {
            c: vec![3.0, 5.0],
            rows: vec![
                (vec![1.0, 0.0], Sens::Le, 4.0),
                (vec![0.0, 2.0], Sens::Le, 12.0),
                (vec![3.0, 2.0], Sens::Le, 18.0),
            ],
        };
        let s = lp.solve(1000);
        assert_eq!(s.issue, LpIssue::Optimal);
        assert!(close(s.x[0], 2.0, 1e-9) && close(s.x[1], 6.0, 1e-9));
        assert!(close(s.objective, 36.0, 1e-9));
        // Prix duaux connus : 0, 1,5, 1.
        assert!(close(s.duals[0], 0.0, 1e-9), "{:?}", s.duals);
        assert!(close(s.duals[1], 1.5, 1e-9), "{:?}", s.duals);
        assert!(close(s.duals[2], 1.0, 1e-9), "{:?}", s.duals);
        // Plages : b3 de 12 à 24 (+6, −6) ; b2 de 6 à 18 (+6, −6).
        assert!(close(s.rhs_range[2].0, 6.0, 1e-9), "{:?}", s.rhs_range);
        assert!(close(s.rhs_range[2].1, 6.0, 1e-9), "{:?}", s.rhs_range);
        assert!(close(s.rhs_range[1].0, 6.0, 1e-9), "{:?}", s.rhs_range);
        assert!(close(s.rhs_range[1].1, 6.0, 1e-9), "{:?}", s.rhs_range);
        // c1 = 3 reste optimal de 0 à 7,5 ; c2 = 5 de 2 à l'infini.
        assert!(close(s.cost_range[0].0, 4.5, 1e-9), "{:?}", s.cost_range);
        assert!(close(s.cost_range[0].1, 3.0, 1e-9), "{:?}", s.cost_range);
        assert!(close(s.cost_range[1].1, 3.0, 1e-9), "{:?}", s.cost_range);
        assert!(s.cost_range[1].0.is_infinite());
    }

    #[test]
    fn deux_phases_infaisable_non_borne() {
        // min x + y (max −x − y) ; x + y ≥ 2 ; x − y = 0 → (1, 1).
        let lp = Lp {
            c: vec![-1.0, -1.0],
            rows: vec![
                (vec![1.0, 1.0], Sens::Ge, 2.0),
                (vec![1.0, -1.0], Sens::Eq, 0.0),
            ],
        };
        let s = lp.solve(1000);
        assert_eq!(s.issue, LpIssue::Optimal);
        assert!(close(s.x[0], 1.0, 1e-9) && close(s.x[1], 1.0, 1e-9));
        let inf = Lp {
            c: vec![1.0],
            rows: vec![(vec![1.0], Sens::Le, 1.0), (vec![1.0], Sens::Ge, 2.0)],
        };
        assert_eq!(inf.solve(100).issue, LpIssue::Infeasible);
        let nb = Lp {
            c: vec![1.0, 0.0],
            rows: vec![(vec![-1.0, 1.0], Sens::Le, 1.0)],
        };
        assert_eq!(nb.solve(100).issue, LpIssue::Unbounded);
        // Second membre négatif : −x ≤ −3 (x ≥ 3), min x.
        let neg = Lp {
            c: vec![-1.0],
            rows: vec![(vec![-1.0], Sens::Le, -3.0)],
        };
        let s = neg.solve(100);
        assert!(close(s.x[0], 3.0, 1e-9));
        assert!(close(s.duals[0], 1.0, 1e-9), "{:?}", s.duals);
        // Nombres non finis : jamais de panique.
        let nan = Lp {
            c: vec![f64::NAN],
            rows: vec![],
        };
        assert_eq!(nan.solve(10).issue, LpIssue::Infeasible);
    }

    #[test]
    fn entiers_sac_a_dos() {
        // max 5a + 4b + 3c ; 2a + 3b + c ≤ 5 ; 4a + b + 2c ≤ 11 ; 3a + 4b + 2c ≤ 8 ; binaires.
        let mut rows = vec![
            (vec![2.0, 3.0, 1.0], Sens::Le, 5.0),
            (vec![4.0, 1.0, 2.0], Sens::Le, 11.0),
            (vec![3.0, 4.0, 2.0], Sens::Le, 8.0),
        ];
        for j in 0..3 {
            let mut u = vec![0.0; 3];
            u[j] = 1.0;
            rows.push((u, Sens::Le, 1.0));
        }
        let lp = Lp {
            c: vec![5.0, 4.0, 3.0],
            rows,
        };
        let unites: Vec<Vec<f64>> = (0..3)
            .map(|j| (0..3).map(|k| f64::from(u8::from(j == k))).collect())
            .collect();
        let s = branch_and_bound(&lp, &unites, 1000);
        assert_eq!(s.issue, LpIssue::Optimal);
        assert_eq!(s.x, vec![1.0, 1.0, 0.0]);
        assert!(close(s.objective, 9.0, 1e-9));
        // Relaxation continue : objectif plus grand, valeurs fractionnaires.
        let r = lp.solve(100);
        assert!(r.objective > 9.0);
    }

    #[test]
    fn nelder_mead_rosenbrock() {
        let mut f = |x: &[f64]| (1.0 - x[0]).powi(2) + 100.0 * (x[1] - x[0] * x[0]).powi(2);
        let r = nelder_mead(&mut f, &[-1.2, 1.0], &[0.5, 0.5], 20_000, 1e-14);
        assert!(
            (r.x[0] - 1.0).abs() < 1e-4 && (r.x[1] - 1.0).abs() < 1e-4,
            "{r:?}"
        );
        let mut g = |_: &[f64]| f64::NAN;
        let r = nelder_mead(&mut g, &[0.0], &[1.0], 50, 1e-9);
        assert!(r.evaluations <= 60);
    }

    #[test]
    fn quantiles() {
        assert!(close(normal_quantile(0.975), 1.959_963_985, 1e-8));
        assert!(close(normal_quantile(0.5), 0.0, 1e-12));
        assert!(close(normal_quantile(0.01), -2.326_347_874, 1e-8));
        assert!(close(student_quantile(0.975, 10.0), 2.228_138_852, 1e-3));
        assert!(normal_quantile(f64::NAN).is_finite());
        assert!(normal_quantile(0.0).is_finite() && normal_quantile(1.0).is_finite());
    }
}
