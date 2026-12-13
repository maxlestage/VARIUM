//! Prévisions : régression linéaire (simple et multiple, comme `DROITEREG` /
//! `LINEST`), croissance exponentielle (`CROISSANCE` / `GROWTH`) et lissage
//! exponentiel triple de Holt-Winters additif (`PREVISION.ETS` /
//! `FORECAST.ETS`), avec détection automatique de la saisonnalité et
//! intervalles de confiance.
//!
//! Les régressions donnent les mêmes nombres qu'Excel et LibreOffice (moindres
//! carrés exacts, décomposition QR). Pour le lissage exponentiel, Excel ne publie
//! pas sa méthode d'ajustement : Varium choisit les paramètres α, β, γ qui
//! minimisent l'erreur quadratique des prévisions à un pas (Nelder–Mead dans
//! [0, 1]³). Les séries régulières (tendance, saison) sont prolongées exactement
//! comme dans Excel ; sur des séries bruitées, les résultats sont très proches
//! sans être identiques au chiffre près.

// Algèbre linéaire : les indices sont la notation naturelle des formules.
#![allow(clippy::needless_range_loop)]

use crate::optim::{nelder_mead, normal_quantile, student_quantile};

/// Erreur d'une prévision (convertie en erreur de cellule par l'évaluateur).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrevErreur {
    /// Tailles différentes (`#N/A`).
    Taille,
    /// Données insuffisantes ou dégénérées (`#DIV/0!`).
    Div0,
    /// Paramètre hors limites (`#NOMBRE!`).
    Nombre,
    /// Valeur incorrecte (`#VALEUR!`).
    Valeur,
}

/// Coefficients et statistiques d'une régression linéaire multiple.
#[derive(Debug, Clone, PartialEq)]
pub struct Regression {
    /// Coefficients des variables explicatives, dans l'ordre des colonnes.
    pub slopes: Vec<f64>,
    /// Ordonnée à l'origine (0 si la constante est imposée nulle).
    pub intercept: f64,
    /// Erreurs types des coefficients (même ordre que `slopes`).
    pub slope_errors: Vec<f64>,
    /// Erreur type de l'ordonnée à l'origine (`#N/A` dans Excel sans constante : NaN).
    pub intercept_error: f64,
    /// Coefficient de détermination R².
    pub r2: f64,
    /// Erreur type de l'estimation de y.
    pub se_y: f64,
    /// Statistique F.
    pub f: f64,
    /// Degrés de liberté.
    pub df: f64,
    /// Somme des carrés de la régression.
    pub ss_reg: f64,
    /// Somme des carrés des résidus.
    pub ss_resid: f64,
}

impl Regression {
    /// Valeur ajustée pour les variables explicatives `x`.
    pub fn predict(&self, x: &[f64]) -> f64 {
        self.intercept + self.slopes.iter().zip(x).map(|(m, v)| m * v).sum::<f64>()
    }

    /// Le tableau de `DROITEREG` : coefficients en ordre inverse puis la
    /// constante ; avec `stats`, cinq lignes (erreurs types, R² et erreur type
    /// de y, F et degrés de liberté, sommes des carrés). `None` : `#N/A`.
    pub fn linest_table(&self, stats: bool, constant: bool) -> Vec<Vec<Option<f64>>> {
        let k = self.slopes.len();
        let mut l1: Vec<Option<f64>> = self.slopes.iter().rev().map(|v| Some(*v)).collect();
        l1.push(Some(self.intercept));
        if !stats {
            return vec![l1];
        }
        let mut l2: Vec<Option<f64>> = self
            .slope_errors
            .iter()
            .rev()
            .map(|v| v.is_finite().then_some(*v))
            .collect();
        l2.push(if constant {
            self.intercept_error
                .is_finite()
                .then_some(self.intercept_error)
        } else {
            None
        });
        let ligne = |a: f64, b: f64| {
            let mut l = vec![None; k + 1];
            l[0] = a.is_finite().then_some(a);
            if k >= 1 {
                l[1] = b.is_finite().then_some(b);
            }
            l
        };
        vec![
            l1,
            l2,
            ligne(self.r2, self.se_y),
            ligne(self.f, self.df),
            ligne(self.ss_reg, self.ss_resid),
        ]
    }
}

/// Régression linéaire de `y` sur les colonnes `x` (une ligne par observation).
/// Les colonnes colinéaires reçoivent un coefficient nul (comme Excel).
pub fn linest(y: &[f64], x: &[Vec<f64>], constant: bool) -> Result<Regression, PrevErreur> {
    linest_interne(y, x, constant)
}

pub(crate) fn linest_interne(
    y: &[f64],
    x: &[Vec<f64>],
    constant: bool,
) -> Result<Regression, PrevErreur> {
    let n = y.len();
    if n == 0 || x.len() != n {
        return Err(PrevErreur::Taille);
    }
    let k = x[0].len();
    if x.iter().any(|r| r.len() != k) {
        return Err(PrevErreur::Taille);
    }
    if y.iter().chain(x.iter().flatten()).any(|v| !v.is_finite()) {
        return Err(PrevErreur::Valeur);
    }
    // Colonnes de la matrice : la constante d'abord (si demandée), puis les x.
    let p = k + usize::from(constant);
    if p == 0 {
        return Err(PrevErreur::Valeur);
    }
    let mut cols: Vec<Vec<f64>> = Vec::with_capacity(p);
    if constant {
        cols.push(vec![1.0; n]);
    }
    for j in 0..k {
        cols.push(x.iter().map(|r| r[j]).collect());
    }
    // Gram-Schmidt modifié avec abandon des colonnes dépendantes : Q (orthonormée),
    // R triangulaire supérieure sur les colonnes gardées.
    let mut q: Vec<Vec<f64>> = Vec::new();
    let mut r = vec![vec![0.0; p]; p];
    let mut gardees: Vec<usize> = Vec::new();
    for (j, col) in cols.iter().enumerate() {
        let norme0 = col.iter().map(|v| v * v).sum::<f64>().sqrt();
        let mut v = col.clone();
        for (qi, &gi) in q.iter().zip(&gardees) {
            let d: f64 = qi.iter().zip(&v).map(|(a, b)| a * b).sum();
            r[gi][j] = d;
            for (vv, qq) in v.iter_mut().zip(qi) {
                *vv -= d * qq;
            }
        }
        // Réorthogonalisation (stabilité).
        for (qi, &gi) in q.iter().zip(&gardees) {
            let d: f64 = qi.iter().zip(&v).map(|(a, b)| a * b).sum();
            r[gi][j] += d;
            for (vv, qq) in v.iter_mut().zip(qi) {
                *vv -= d * qq;
            }
        }
        let norme = v.iter().map(|a| a * a).sum::<f64>().sqrt();
        if norme > 1e-10 * norme0.max(1e-300) && norme > 1e-300 {
            r[j][j] = norme;
            q.push(v.iter().map(|a| a / norme).collect());
            gardees.push(j);
        }
    }
    let kk = gardees.len();
    // Coefficients : R_g β_g = Qᵀ y.
    let qty: Vec<f64> = q
        .iter()
        .map(|qi| qi.iter().zip(y).map(|(a, b)| a * b).sum())
        .collect();
    let mut beta_g = vec![0.0; kk];
    for a in (0..kk).rev() {
        let ja = gardees[a];
        let mut s = qty[a];
        for b in a + 1..kk {
            s -= r[ja][gardees[b]] * beta_g[b];
        }
        beta_g[a] = s / r[ja][ja];
    }
    let mut beta = vec![0.0; p];
    for (a, &j) in gardees.iter().enumerate() {
        beta[j] = beta_g[a];
    }
    let ajuste = |i: usize| -> f64 { (0..p).map(|j| cols[j][i] * beta[j]).sum() };
    let ss_resid: f64 = (0..n).map(|i| (y[i] - ajuste(i)).powi(2)).sum();
    let ss_total = if constant {
        let m = y.iter().sum::<f64>() / n as f64;
        y.iter().map(|v| (v - m).powi(2)).sum::<f64>()
    } else {
        y.iter().map(|v| v * v).sum::<f64>()
    };
    let ss_reg = (ss_total - ss_resid).max(0.0);
    let df = n as f64 - kk as f64;
    let v1 = kk as f64 - f64::from(u8::from(constant));
    let sigma2 = if df > 0.0 { ss_resid / df } else { f64::NAN };
    // (RᵀR)⁻¹ = R⁻¹ R⁻ᵀ sur les colonnes gardées.
    let mut rinv = vec![vec![0.0; kk]; kk];
    for c in 0..kk {
        for a in (0..=c).rev() {
            let ja = gardees[a];
            let mut s = if a == c { 1.0 } else { 0.0 };
            for b in a + 1..=c {
                s -= r[ja][gardees[b]] * rinv[b][c];
            }
            rinv[a][c] = s / r[ja][ja];
        }
    }
    let mut se = vec![f64::NAN; p];
    for (a, &j) in gardees.iter().enumerate() {
        let d: f64 = (a..kk).map(|c| rinv[a][c] * rinv[a][c]).sum();
        se[j] = (sigma2 * d).sqrt();
    }
    for (j, s) in se.iter_mut().enumerate() {
        if !gardees.contains(&j) {
            *s = 0.0;
        }
    }
    let (intercept, intercept_error, off) = if constant {
        (beta[0], se[0], 1)
    } else {
        (0.0, f64::NAN, 0)
    };
    let r2 = if ss_total > 0.0 {
        ss_reg / ss_total
    } else {
        f64::NAN
    };
    let f = if v1 > 0.0 && df > 0.0 && ss_resid > 0.0 {
        (ss_reg / v1) / (ss_resid / df)
    } else {
        f64::NAN
    };
    Ok(Regression {
        slopes: beta[off..].to_vec(),
        intercept,
        slope_errors: se[off..].to_vec(),
        intercept_error,
        r2,
        se_y: sigma2.sqrt(),
        f,
        df,
        ss_reg,
        ss_resid,
    })
}

// ---------------------------------------------------------------------------------
// Lissage exponentiel triple (Holt-Winters additif)
// ---------------------------------------------------------------------------------

/// Modèle de Holt-Winters additif ajusté sur une série régulière.
#[derive(Debug, Clone, PartialEq)]
pub struct Ets {
    /// Coefficient de lissage du niveau.
    pub alpha: f64,
    /// Coefficient de lissage de la tendance.
    pub beta: f64,
    /// Coefficient de lissage de la saison.
    pub gamma: f64,
    /// Longueur de la saison (1 : pas de saison).
    pub season: usize,
    level: f64,
    trend: f64,
    seasonal: Vec<f64>,
    /// Écart type des erreurs à un pas.
    pub sigma: f64,
    /// Nombre de points de la série.
    pub n: usize,
}

/// Longueur maximale d'une saison (comme Excel : 8 760, une année en heures).
pub const MAX_SEASON: usize = 8760;
/// Nombre maximal de points pour l'ajustement (au-delà, `#NOMBRE!`).
pub const MAX_POINTS: usize = 100_000;

/// Saisonnalité détectée : le décalage d'autocorrélation le plus marqué de la
/// série sans sa tendance, s'il est significatif ; 1 sinon (pas de saison).
pub fn detect_season(y: &[f64]) -> usize {
    let n = y.len();
    if n < 6 {
        return 1;
    }
    // Retirer la tendance linéaire.
    let xs: Vec<Vec<f64>> = (0..n).map(|i| vec![i as f64]).collect();
    let r = match linest_interne(y, &xs, true) {
        Ok(r) => r,
        Err(_) => return 1,
    };
    let d: Vec<f64> = (0..n).map(|i| y[i] - r.predict(&[i as f64])).collect();
    let var: f64 = d.iter().map(|v| v * v).sum();
    if var <= 1e-12 * (1.0 + y.iter().map(|v| v * v).sum::<f64>()) {
        return 1;
    }
    let max_lag = (n / 2).min(MAX_SEASON);
    // Autocorrélation non biaisée : les multiples de la vraie saison ont à peu
    // près la même valeur qu'elle, et l'on garde alors le plus court.
    let acf: Vec<f64> = (0..=max_lag)
        .map(|lag| {
            if lag == 0 {
                return 1.0;
            }
            let s: f64 = (lag..n).map(|i| d[i] * d[i - lag]).sum();
            (s / (n - lag) as f64) / (var / n as f64)
        })
        .collect();
    let seuil = (2.0 / (n as f64).sqrt()).max(0.2);
    let pics: Vec<(usize, f64)> = (2..=max_lag)
        .filter(|&lag| {
            let a = acf[lag];
            let droite = acf.get(lag + 1).copied().unwrap_or(f64::NEG_INFINITY);
            a > seuil && a >= acf[lag - 1] && a >= droite && 2 * lag <= n
        })
        .map(|lag| (lag, acf[lag]))
        .collect();
    let Some(max) = pics.iter().map(|p| p.1).reduce(f64::max) else {
        return 1;
    };
    let best = pics.iter().find(|p| p.1 >= max - 0.1).copied();
    best.map_or(1, |(l, _)| l)
}

impl Ets {
    /// Ajuste le modèle sur `y` (pas régulier) avec la saison donnée (`None` :
    /// détection automatique ; 1 : sans saison).
    pub fn fit(y: &[f64], season: Option<usize>) -> Option<Ets> {
        let n = y.len();
        if !(3..=MAX_POINTS).contains(&n) || y.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let mut m = season.unwrap_or_else(|| detect_season(y)).max(1);
        if m > MAX_SEASON || 2 * m > n {
            m = 1;
        }
        // Valeurs de départ : moyenne des premières saisons, tendance entre elles.
        let mut seasonal = vec![0.0; m];
        let (level0, trend0) = if m > 1 {
            let saisons = n / m;
            let moyennes: Vec<f64> = (0..saisons)
                .map(|s| y[s * m..(s + 1) * m].iter().sum::<f64>() / m as f64)
                .collect();
            let t = if saisons >= 2 {
                (moyennes[saisons - 1] - moyennes[0]) / ((saisons - 1) * m) as f64
            } else {
                0.0
            };
            for (i, s) in seasonal.iter_mut().enumerate() {
                let mut acc = 0.0;
                for (k, moy) in moyennes.iter().enumerate() {
                    // Écart à la moyenne de la saison, corrigé de la tendance.
                    let centre = moy + t * (i as f64 - (m as f64 - 1.0) / 2.0);
                    acc += y[k * m + i] - centre;
                }
                *s = acc / saisons as f64;
            }
            let moy_s = seasonal.iter().sum::<f64>() / m as f64;
            for s in &mut seasonal {
                *s -= moy_s;
            }
            (moyennes[0] - t * (m as f64 + 1.0) / 2.0, t)
        } else {
            let k = n.min(4);
            let xs: Vec<Vec<f64>> = (0..k).map(|i| vec![i as f64]).collect();
            let r = linest_interne(&y[..k], &xs, true).ok()?;
            let t = r.slopes[0];
            (r.intercept - t, t)
        };
        let sse = |p: &[f64]| -> f64 {
            let (a, b, g) = (p[0], p[1], p[2]);
            if !(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b) || !(0.0..=1.0).contains(&g) {
                return f64::INFINITY;
            }
            let mut e = Etat {
                level: level0,
                trend: trend0,
                seasonal: seasonal.clone(),
            };
            let mut s = 0.0;
            for (t, v) in y.iter().enumerate() {
                let err = e.pas(*v, t, m, a, b, g);
                s += err * err;
            }
            s
        };
        // Grille grossière puis Nelder–Mead.
        let mut best = (f64::INFINITY, [0.5, 0.1, 0.1]);
        let gammas: &[f64] = if m > 1 { &[0.05, 0.3, 0.7] } else { &[0.0] };
        for &a in &[0.1, 0.3, 0.5, 0.7, 0.9, 1.0] {
            for &b in &[0.0, 0.05, 0.2, 0.5] {
                for &g in gammas {
                    let v = sse(&[a, b, g]);
                    if v < best.0 {
                        best = (v, [a, b, g]);
                    }
                }
            }
        }
        let mut f = |p: &[f64]| {
            let g = if m > 1 { p[2] } else { 0.0 };
            sse(&[p[0], p[1], g])
        };
        let r = nelder_mead(&mut f, &best.1, &[0.05, 0.05, 0.05], 1500, 1e-12);
        let p = if r.value < best.0 {
            r.x
        } else {
            best.1.to_vec()
        };
        let (alpha, beta, gamma) = (p[0], p[1], if m > 1 { p[2] } else { 0.0 });
        let mut e = Etat {
            level: level0,
            trend: trend0,
            seasonal,
        };
        let mut sse_final = 0.0;
        for (t, v) in y.iter().enumerate() {
            let err = e.pas(*v, t, m, alpha, beta, gamma);
            sse_final += err * err;
        }
        let libres = n.saturating_sub(3).max(1);
        Some(Ets {
            alpha,
            beta,
            gamma,
            season: m,
            level: e.level,
            trend: e.trend,
            seasonal: e.seasonal,
            sigma: (sse_final / libres as f64).sqrt(),
            n,
        })
    }

    /// Prévision à `h` pas après le dernier point (`h` peut être fractionnaire :
    /// interpolation entre les pas entiers voisins).
    pub fn forecast(&self, h: f64) -> f64 {
        if !h.is_finite() {
            return f64::NAN;
        }
        let entier = |k: i64| -> f64 {
            let saison = if self.season > 1 {
                // Le pas t = n − 1 + k utilise la saison de même phase.
                let idx = (self.n as i64 - 1 + k).rem_euclid(self.season as i64) as usize;
                self.seasonal[idx]
            } else {
                0.0
            };
            self.level + k as f64 * self.trend + saison
        };
        let k0 = h.floor();
        let fr = h - k0;
        let k0 = k0.clamp(-1e12, 1e12) as i64;
        let a = entier(k0);
        if fr < 1e-12 {
            a
        } else {
            a + fr * (entier(k0 + 1) - a)
        }
    }

    /// Demi-largeur de l'intervalle de confiance à `h` pas, au niveau `level`
    /// (0,95 par défaut dans Excel).
    pub fn confidence(&self, h: f64, level: f64) -> f64 {
        let h = h.max(1.0).ceil().min(1e7) as usize;
        let m = self.season.max(1);
        let mut var = 1.0;
        for j in 1..h {
            let mut c = self.alpha * (1.0 + j as f64 * self.beta);
            if m > 1 && j % m == 0 {
                c += self.gamma;
            }
            var += c * c;
        }
        let q = student_quantile(0.5 + level / 2.0, (self.n as f64 - 3.0).max(1.0));
        let q = if q.is_finite() {
            q
        } else {
            normal_quantile(0.5 + level / 2.0)
        };
        q * self.sigma * var.sqrt()
    }
}

struct Etat {
    level: f64,
    trend: f64,
    seasonal: Vec<f64>,
}

impl Etat {
    /// Intègre l'observation `v` au pas `t` ; renvoie l'erreur de prévision à un pas.
    fn pas(&mut self, v: f64, t: usize, m: usize, a: f64, b: f64, g: f64) -> f64 {
        let si = t % m;
        let s_old = if m > 1 { self.seasonal[si] } else { 0.0 };
        let prevu = self.level + self.trend + s_old;
        let err = v - prevu;
        let (level_old, trend_old) = (self.level, self.trend);
        self.level = a * (v - s_old) + (1.0 - a) * (level_old + trend_old);
        self.trend = b * (self.level - level_old) + (1.0 - b) * trend_old;
        if m > 1 {
            self.seasonal[si] = g * (v - level_old - trend_old) + (1.0 - g) * s_old;
        }
        err
    }
}

/// Série régulière tirée d'une chronologie : valeurs regroupées par date
/// (`aggregation` : 1 moyenne, 2 nombre, 3 nombre de valeurs, 4 max, 5 médiane,
/// 6 min, 7 somme), trous complétés (`completion` : interpolation, ou 0).
/// Renvoie (série, début, pas).
pub(crate) fn serie_reguliere(
    values: &[f64],
    timeline: &[f64],
    completion: bool,
    aggregation: u8,
) -> Result<(Vec<f64>, f64, f64), PrevErreur> {
    if values.len() != timeline.len() {
        return Err(PrevErreur::Taille);
    }
    if values.len() < 3 {
        return Err(PrevErreur::Valeur);
    }
    if values.len() > MAX_POINTS {
        return Err(PrevErreur::Nombre);
    }
    let mut paires: Vec<(f64, f64)> = timeline.iter().zip(values).map(|(t, v)| (*t, *v)).collect();
    if paires.iter().any(|(t, v)| !t.is_finite() || !v.is_finite()) {
        return Err(PrevErreur::Valeur);
    }
    paires.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    // Regroupement des dates identiques.
    let mut groupes: Vec<(f64, Vec<f64>)> = Vec::new();
    for (t, v) in paires {
        match groupes.last_mut() {
            Some((tt, vs)) if (*tt - t).abs() < 1e-9 => vs.push(v),
            _ => groupes.push((t, vec![v])),
        }
    }
    let agreger = |vs: &Vec<f64>| -> f64 {
        let n = vs.len() as f64;
        match aggregation {
            2 | 3 => n,
            4 => vs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            5 => {
                let mut s = vs.clone();
                s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let k = s.len() / 2;
                if s.len() % 2 == 1 {
                    s[k]
                } else {
                    (s[k - 1] + s[k]) / 2.0
                }
            }
            6 => vs.iter().copied().fold(f64::INFINITY, f64::min),
            7 => vs.iter().sum(),
            _ => vs.iter().sum::<f64>() / n,
        }
    };
    if groupes.len() < 3 {
        return Err(PrevErreur::Valeur);
    }
    // Pas : le plus petit écart (Excel exige un pas constant, les trous étant permis).
    let pas = groupes
        .windows(2)
        .map(|w| w[1].0 - w[0].0)
        .fold(f64::INFINITY, f64::min);
    if pas.is_nan() || pas <= 0.0 {
        return Err(PrevErreur::Nombre);
    }
    let debut = groupes[0].0;
    let fin = groupes[groupes.len() - 1].0;
    let longueur = ((fin - debut) / pas).round() + 1.0;
    if longueur.is_nan() || longueur > MAX_POINTS as f64 {
        return Err(PrevErreur::Nombre);
    }
    let longueur = longueur as usize;
    let mut serie: Vec<Option<f64>> = vec![None; longueur];
    for (t, vs) in &groupes {
        let k = (t - debut) / pas;
        if (k - k.round()).abs() > 1e-6 {
            // Dates qui ne tombent pas sur le pas : chronologie irrégulière.
            return Err(PrevErreur::Nombre);
        }
        if let Some(slot) = serie.get_mut(k.round() as usize) {
            *slot = Some(agreger(vs));
        }
    }
    // Complétion des trous.
    let mut out = vec![0.0; longueur];
    let mut i = 0;
    while i < longueur {
        match serie[i] {
            Some(v) => {
                out[i] = v;
                i += 1;
            }
            None => {
                let j = (i..longueur)
                    .find(|&j| serie[j].is_some())
                    .unwrap_or(longueur);
                let avant = i.checked_sub(1).and_then(|k| serie[k]).unwrap_or(0.0);
                let apres = serie.get(j).copied().flatten().unwrap_or(avant);
                for (k, slot) in out.iter_mut().enumerate().take(j).skip(i) {
                    *slot = if completion {
                        let f = (k + 1 - i) as f64 / (j + 1 - i) as f64;
                        avant + f * (apres - avant)
                    } else {
                        0.0
                    };
                }
                i = j;
            }
        }
    }
    Ok((out, debut, pas))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * (1.0 + b.abs())
    }

    #[test]
    fn droitereg_simple() {
        let y = [1.0, 9.0, 5.0, 7.0];
        let x: Vec<Vec<f64>> = [0.0, 4.0, 2.0, 3.0].iter().map(|v| vec![*v]).collect();
        let r = linest_interne(&y, &x, true).unwrap();
        assert!(close(r.slopes[0], 2.0, 1e-12));
        assert!(close(r.intercept, 1.0, 1e-12));
    }

    /// Exemple 4 de l'aide Microsoft de LINEST (immeubles de bureaux).
    #[test]
    fn droitereg_multiple_comme_excel() {
        let x1 = [
            2310.0, 2333.0, 2356.0, 2379.0, 2402.0, 2425.0, 2448.0, 2471.0, 2494.0, 2517.0, 2540.0,
        ];
        let x2 = [2.0, 2.0, 3.0, 3.0, 2.0, 4.0, 2.0, 2.0, 3.0, 4.0, 2.0];
        let x3 = [2.0, 2.0, 1.5, 2.0, 3.0, 2.0, 1.5, 2.0, 3.0, 4.0, 3.0];
        let x4 = [
            20.0, 12.0, 33.0, 43.0, 53.0, 23.0, 99.0, 34.0, 23.0, 55.0, 22.0,
        ];
        let y = [
            142000.0, 144000.0, 151000.0, 150000.0, 139000.0, 169000.0, 126000.0, 142900.0,
            163000.0, 169000.0, 149000.0,
        ];
        let x: Vec<Vec<f64>> = (0..11).map(|i| vec![x1[i], x2[i], x3[i], x4[i]]).collect();
        let r = linest_interne(&y, &x, true).unwrap();
        assert!(close(r.slopes[3], -234.2371645, 1e-8), "{:?}", r.slopes);
        assert!(close(r.slopes[2], 2553.21066, 1e-8));
        assert!(close(r.slopes[1], 12529.76817, 1e-8));
        assert!(close(r.slopes[0], 27.64138737, 1e-8));
        assert!(close(r.intercept, 52317.83051, 1e-8));
        assert!(close(r.r2, 0.996747993, 1e-8));
        assert!(close(r.se_y, 970.5784629, 1e-8));
        assert!(close(r.f, 459.7536742, 1e-8));
        assert_eq!(r.df, 6.0);
        assert!(close(r.ss_reg, 1732393319.0, 1e-8));
        assert!(close(r.ss_resid, 5652135.316, 1e-8));
        assert!(close(r.slope_errors[3], 13.26801148, 1e-7));
        assert!(close(r.slope_errors[0], 5.429374042, 1e-7));
        assert!(close(r.intercept_error, 12237.3616, 1e-7));
        let t = r.linest_table(true, true);
        assert_eq!(t.len(), 5);
        assert_eq!(t[0].len(), 5);
        assert_eq!(t[2][2], None);
    }

    #[test]
    fn colineaire_et_degenere() {
        // x2 = 2·x1 : la seconde colonne est abandonnée (coefficient nul).
        let y = [1.0, 3.0, 5.0, 7.0];
        let x: Vec<Vec<f64>> = (0..4).map(|i| vec![i as f64, 2.0 * i as f64]).collect();
        let r = linest_interne(&y, &x, true).unwrap();
        assert!(close(r.slopes[0], 2.0, 1e-9));
        assert_eq!(r.slopes[1], 0.0);
        assert!(close(r.intercept, 1.0, 1e-9));
        assert!(linest_interne(&[], &[], true).is_err());
        assert!(linest_interne(&[1.0], &[vec![1.0], vec![2.0]], true).is_err());
        assert!(linest_interne(&[f64::NAN], &[vec![1.0]], true).is_err());
        // Constante nulle.
        let r =
            linest_interne(&[2.0, 4.0, 6.0], &[vec![1.0], vec![2.0], vec![3.0]], false).unwrap();
        assert!(close(r.slopes[0], 2.0, 1e-12));
        assert_eq!(r.intercept, 0.0);
    }

    #[test]
    fn saison_et_tendance_exactes() {
        // Tendance + saison de 4, sans bruit : prolongée exactement.
        let motif = [10.0, -5.0, 3.0, -8.0];
        let f = |t: usize| 100.0 + 2.0 * t as f64 + motif[t % 4];
        let y: Vec<f64> = (0..24).map(f).collect();
        assert_eq!(detect_season(&y), 4);
        let e = Ets::fit(&y, None).unwrap();
        assert_eq!(e.season, 4);
        for h in 1..=8 {
            let attendu = f(23 + h);
            assert!(
                close(e.forecast(h as f64), attendu, 1e-6),
                "h={h} {} {attendu} {e:?}",
                e.forecast(h as f64)
            );
        }
        assert!(e.confidence(1.0, 0.95) < 1e-3);
        // Droite : pas de saison.
        let y: Vec<f64> = (0..20).map(|t| 5.0 + 3.0 * t as f64).collect();
        assert_eq!(detect_season(&y), 1);
        let e = Ets::fit(&y, None).unwrap();
        assert!(close(e.forecast(5.0), 5.0 + 3.0 * 24.0, 1e-6));
        // Saison mensuelle sur trois ans.
        let y: Vec<f64> = (0..36)
            .map(|t| 50.0 + (t as f64 * std::f64::consts::TAU / 12.0).sin() * 20.0)
            .collect();
        assert_eq!(detect_season(&y), 12);
    }

    #[test]
    fn intervalle_croit_avec_l_horizon() {
        let mut s = 12345u64;
        let y: Vec<f64> = (0..40)
            .map(|t| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                10.0 + 0.5 * t as f64 + (s % 1000) as f64 / 500.0
            })
            .collect();
        let e = Ets::fit(&y, Some(1)).unwrap();
        let c1 = e.confidence(1.0, 0.95);
        let c5 = e.confidence(5.0, 0.95);
        assert!(c1 > 0.0 && c5 >= c1, "{c1} {c5}");
        assert!(e.confidence(1.0, 0.99) > c1);
    }

    #[test]
    fn chronologie() {
        let (s, debut, pas) =
            serie_reguliere(&[1.0, 3.0, 4.0, 6.0], &[10.0, 12.0, 12.0, 16.0], true, 1).unwrap();
        assert_eq!((debut, pas), (10.0, 2.0));
        assert_eq!(s, vec![1.0, 3.5, 4.75, 6.0]);
        let (s, _, _) =
            serie_reguliere(&[1.0, 3.0, 4.0, 6.0], &[10.0, 12.0, 12.0, 16.0], false, 7).unwrap();
        assert_eq!(s, vec![1.0, 7.0, 0.0, 6.0]);
        assert!(serie_reguliere(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.7], true, 1).is_err());
        assert!(serie_reguliere(&[1.0, 2.0], &[1.0, 2.0, 3.0], true, 1).is_err());
        assert!(serie_reguliere(&[1.0, 2.0, 3.0], &[0.0, 1e-300, 1e300], true, 1).is_err());
    }

    #[test]
    fn jamais_de_panique() {
        let mut s = 99u64;
        for _ in 0..300 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let n = (s % 30) as usize;
            let y: Vec<f64> = (0..n)
                .map(|i| match (s >> (i % 50)) % 7 {
                    0 => 0.0,
                    1 => 1e300,
                    2 => -1e-300,
                    _ => ((s >> 3) % 1000) as f64 - 500.0 + i as f64,
                })
                .collect();
            let _ = detect_season(&y);
            if let Some(e) = Ets::fit(&y, Some((s % 9) as usize)) {
                let _ = e.forecast((s % 20) as f64 * 0.7);
                let _ = e.confidence(3.0, 0.9);
            }
            let x: Vec<Vec<f64>> = (0..n).map(|i| vec![(i % 3) as f64]).collect();
            let _ = linest_interne(&y, &x, s.is_multiple_of(2));
        }
    }
}
