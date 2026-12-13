//! Anomalies et doublons : ce qui cloche dans un tableau, expliqué en clair.
//!
//! [`Workbook::detect_anomalies`] examine chaque colonne d'une plage :
//!
//! - **valeurs aberrantes** : score z robuste (médiane et écart absolu médian,
//!   seuil de 3,5 d'Iglewicz et Hoaglin) ;
//! - **erreurs de virgule** : un montant aberrant environ 10, 100 ou 1 000 fois
//!   plus grand (ou plus petit) que les autres ;
//! - **sauts brutaux** dans une série (variation d'une ligne à la suivante très
//!   au-delà des variations habituelles) ;
//! - **dates dans le désordre** dans une colonne de dates presque triée ;
//! - **fautes de frappe** : une valeur rare très proche (distance d'édition)
//!   d'une valeur fréquente, ou qui n'en diffère que par la casse ou les espaces.
//!
//! [`Workbook::find_duplicates`] regroupe les lignes identiques, ou presque
//! identiques avec `fuzzy` (casse, accents, ponctuation, petites fautes).
//!
//! Chaque remarque s'explique dans les six langues ([`Anomaly::explanation_in`]).

use std::collections::HashMap;

use crate::format::{NumberFormat, format_general};
use crate::i18n::message_in;
use crate::refs::{CellRef, Range, col_name};
use crate::value::Value;
use crate::workbook::{Workbook, collation_key};
use varium_core::Lang;

/// Nombre maximal de lignes examinées.
pub const MAX_ANOMALY_ROWS: u32 = 100_000;
/// Nombre maximal de remarques renvoyées.
pub const MAX_ANOMALIES: usize = 1000;

/// Nature d'une anomalie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnomalyKind {
    /// Valeur très éloignée des autres de la colonne.
    Outlier,
    /// Montant environ 10ᵏ fois trop grand ou trop petit (virgule mal placée).
    DecimalShift,
    /// Variation brutale d'une ligne à la suivante dans une série.
    Jump,
    /// Date antérieure à la précédente dans une colonne triée.
    DateOrder,
    /// Valeur rare très proche d'une valeur fréquente.
    Typo,
    /// Même valeur qu'une autre, à la casse ou aux espaces près.
    Variant,
}

/// Une anomalie trouvée.
#[derive(Debug, Clone, PartialEq)]
pub struct Anomaly {
    pub kind: AnomalyKind,
    pub cell: CellRef,
    /// Titre de la colonne (ou sa lettre).
    pub column: String,
    /// Valeur affichée de la cellule.
    pub value: String,
    /// Ce qui était attendu : valeur proche, plage habituelle, valeur précédente…
    pub expected: String,
    /// Valeur de comparaison secondaire (borne haute, nombre d'occurrences…).
    pub detail: String,
    /// Gravité de 0 à 1.
    pub score: f64,
    /// Autres cellules en cause (valeur précédente, valeur fréquente…).
    pub related: Vec<CellRef>,
}

impl Anomaly {
    /// Explication en français.
    pub fn explanation(&self) -> String {
        let (v, e, d, c) = (&self.value, &self.expected, &self.detail, &self.column);
        match self.kind {
            AnomalyKind::Outlier => format!(
                "« {v} » sort de l'ordinaire dans la colonne {c} : les valeurs habituelles vont de {e} à {d}"
            ),
            AnomalyKind::DecimalShift => format!(
                "« {v} » est environ {d} fois plus grand que les autres valeurs de la colonne {c} (autour de {e}) : erreur de virgule ?"
            ),
            AnomalyKind::Jump => format!(
                "Saut brutal dans la colonne {c} : de {e} à {v} (variation habituelle : {d} environ)"
            ),
            AnomalyKind::DateOrder => format!(
                "La date {v} est antérieure à la précédente ({e}) : les dates ne sont plus dans l'ordre"
            ),
            AnomalyKind::Typo => format!(
                "« {v} » ressemble à « {e} » ({d} fois dans la colonne) : faute de frappe ?"
            ),
            AnomalyKind::Variant => {
                format!("« {v} » et « {e} » ne diffèrent que par les majuscules ou les espaces")
            }
        }
    }

    /// Explication dans la langue donnée.
    pub fn explanation_in(&self, lang: Lang) -> String {
        message_in(lang, &self.explanation())
    }
}

/// Un groupe de lignes en double.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateGroup {
    /// Lignes (index à partir de 0), dans l'ordre ; la première est l'originale.
    pub rows: Vec<u32>,
    /// Lignes identiques (sinon presque identiques).
    pub exact: bool,
    /// Ressemblance de 0 à 1 (1 pour des lignes identiques).
    pub similarity: f64,
    /// Contenu de la première ligne (valeurs comparées, séparées par « | »).
    pub sample: String,
}

impl DuplicateGroup {
    /// Numéros de lignes à la manière du tableur (« 3, 8, 12 »).
    fn lignes(&self) -> String {
        self.rows
            .iter()
            .map(|r| (r + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Explication en français.
    pub fn explanation(&self) -> String {
        if self.exact {
            format!(
                "Lignes identiques : {} (« {} »)",
                self.lignes(),
                self.sample
            )
        } else {
            format!(
                "Lignes presque identiques : {} (« {} »)",
                self.lignes(),
                self.sample
            )
        }
    }

    /// Explication dans la langue donnée.
    pub fn explanation_in(&self, lang: Lang) -> String {
        message_in(lang, &self.explanation())
    }
}

/// Distance d'édition de Damerau (transpositions comprises), bornée : renvoie
/// `max + 1` dès qu'elle dépasse `max`.
pub(crate) fn distance(a: &[char], b: &[char], max: usize) -> usize {
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > max {
        return max + 1;
    }
    let mut d2 = vec![0usize; m + 1];
    let mut d1: Vec<usize> = (0..=m).collect();
    let mut d0 = vec![0usize; m + 1];
    for i in 1..=n {
        d0[0] = i;
        let mut min_ligne = d0[0];
        for j in 1..=m {
            let cout = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d1[j] + 1).min(d0[j - 1] + 1).min(d1[j - 1] + cout);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d2[j - 2] + 1);
            }
            d0[j] = v;
            min_ligne = min_ligne.min(v);
        }
        if min_ligne > max {
            return max + 1;
        }
        std::mem::swap(&mut d2, &mut d1);
        std::mem::swap(&mut d1, &mut d0);
    }
    d1[m]
}

/// Forme comparable d'un texte : minuscules sans accents, ponctuation retirée,
/// espaces réduits.
fn forme_floue(s: &str) -> String {
    let k = collation_key(s);
    let mut out = String::with_capacity(k.len());
    let mut espace = false;
    for c in k.chars() {
        if c.is_alphanumeric() {
            if espace && !out.is_empty() {
                out.push(' ');
            }
            espace = false;
            out.push(c);
        } else {
            espace = true;
        }
    }
    out
}

/// Minuscules et espaces réduits (casse et espaces seulement).
fn forme_casse(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn mediane(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n == 0 {
        return f64::NAN;
    }
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Écart robuste : 1,4826 × écart absolu médian, sinon 1,2533 × écart absolu moyen.
fn echelle_robuste(v: &[f64], med: f64) -> f64 {
    let mut dev: Vec<f64> = v.iter().map(|x| (x - med).abs()).collect();
    let mad = mediane(&mut dev);
    if mad > 0.0 {
        1.4826 * mad
    } else {
        1.2533 * dev.iter().sum::<f64>() / dev.len().max(1) as f64
    }
}

/// Plage lue : lignes (sans l'en-tête), titres des colonnes.
struct Tableau {
    lignes: Vec<u32>,
    colonnes: Vec<u32>,
    titres: Vec<String>,
}

impl Workbook {
    fn tableau(&self, sheet: usize, range: Range) -> Option<Tableau> {
        if sheet >= self.sheets.len() {
            return None;
        }
        let (rows, cols) = self.used_size(sheet);
        if rows == 0 || range.start.row >= rows || range.start.col >= cols {
            return None;
        }
        let r1 = range
            .end
            .row
            .min(rows - 1)
            .min(range.start.row + MAX_ANOMALY_ROWS);
        let c1 = range.end.col.min(cols - 1).min(range.start.col + 255);
        let colonnes: Vec<u32> = (range.start.col..=c1).collect();
        let premiere = range.start.row;
        // En-tête : première ligne entièrement en texte, et dessous des nombres
        // dans au moins une colonne ou des valeurs différentes de ce titre.
        let entete = r1 > premiere + 1 && {
            let tous_texte = colonnes.iter().all(|&c| {
                matches!(
                    self.value(sheet, CellRef::new(premiere, c)),
                    Value::Text(_) | Value::Empty
                )
            }) && colonnes
                .iter()
                .any(|&c| !self.value(sheet, CellRef::new(premiere, c)).is_empty());
            let dessous_nombres = colonnes.iter().any(|&c| {
                (premiere + 1..=r1.min(premiere + 20))
                    .any(|r| matches!(self.value(sheet, CellRef::new(r, c)), Value::Number(_)))
            });
            let titres_uniques = colonnes.iter().all(|&c| {
                let t = self.display(sheet, CellRef::new(premiere, c));
                t.is_empty()
                    || !(premiere + 1..=r1.min(premiere + 2000))
                        .any(|r| self.display(sheet, CellRef::new(r, c)) == t)
            });
            tous_texte && (dessous_nombres || titres_uniques)
        };
        let debut = if entete { premiere + 1 } else { premiere };
        let titres = colonnes
            .iter()
            .map(|&c| {
                let t = if entete {
                    self.display(sheet, CellRef::new(premiere, c))
                } else {
                    String::new()
                };
                if t.trim().is_empty() {
                    col_name(c)
                } else {
                    t.trim().to_string()
                }
            })
            .collect();
        Some(Tableau {
            lignes: (debut..=r1).collect(),
            colonnes,
            titres,
        })
    }

    /// Cherche les anomalies de la plage (valeurs aberrantes, erreurs de virgule, sauts, dates
    /// dans le désordre, fautes de frappe), triées par
    /// position. Rien n'est modifié ; jamais de panique.
    pub fn detect_anomalies(&self, sheet: usize, range: Range) -> Vec<Anomaly> {
        let Some(t) = self.tableau(sheet, range) else {
            return Vec::new();
        };
        let mut out: Vec<Anomaly> = Vec::new();
        // Une colonne de dates triée fait des autres colonnes des séries.
        let mut date_triee = false;
        for (k, &c) in t.colonnes.iter().enumerate() {
            let titre = &t.titres[k];
            let mut nombres: Vec<(CellRef, f64)> = Vec::new();
            let mut textes: Vec<(CellRef, String)> = Vec::new();
            let mut dates = false;
            for &r in &t.lignes {
                let at = CellRef::new(r, c);
                match self.value(sheet, at) {
                    Value::Number(n) if n.is_finite() => {
                        if self.format(sheet, at).number == NumberFormat::Date {
                            dates = true;
                        }
                        nombres.push((at, n));
                    }
                    Value::Text(s) if !s.trim().is_empty() => textes.push((at, s)),
                    _ => {}
                }
            }
            let total = nombres.len() + textes.len();
            if total == 0 {
                continue;
            }
            if nombres.len() * 10 >= total * 8 {
                if dates {
                    let avant = out.len();
                    dates_desordre(self, sheet, titre, &nombres, &mut out);
                    date_triee |= out.len() == avant && nombres.len() >= 4;
                } else {
                    aberrantes(self, sheet, titre, &nombres, &mut out);
                }
            } else if textes.len() * 10 >= total * 8 {
                fautes(titre, &textes, &mut out);
            }
        }
        // Sauts : colonnes numériques qui forment une série.
        for (k, &c) in t.colonnes.iter().enumerate() {
            let mut nombres: Vec<(CellRef, f64)> = Vec::new();
            let mut dates = false;
            for &r in &t.lignes {
                let at = CellRef::new(r, c);
                if let Value::Number(n) = self.value(sheet, at)
                    && n.is_finite()
                {
                    dates |= self.format(sheet, at).number == NumberFormat::Date;
                    nombres.push((at, n));
                }
            }
            if dates || nombres.len() < 6 {
                continue;
            }
            sauts(self, sheet, &t.titres[k], &nombres, date_triee, &mut out);
        }
        out.sort_by(|a, b| {
            (a.cell.row, a.cell.col)
                .cmp(&(b.cell.row, b.cell.col))
                .then(b.score.total_cmp(&a.score))
        });
        out.dedup_by(|a, b| a.cell == b.cell && a.kind == b.kind);
        out.truncate(MAX_ANOMALIES);
        out
    }

    /// Lignes en double de la plage, comparées sur `columns` (index de colonnes
    /// de la feuille ; vide : toutes les colonnes de la plage). Avec `fuzzy`,
    /// aussi les lignes presque identiques. La ligne d'en-tête est ignorée.
    pub fn find_duplicates(
        &self,
        sheet: usize,
        range: Range,
        columns: &[u32],
        fuzzy: bool,
    ) -> Vec<DuplicateGroup> {
        let Some(t) = self.tableau(sheet, range) else {
            return Vec::new();
        };
        let cols: Vec<u32> = if columns.is_empty() {
            t.colonnes.clone()
        } else {
            columns
                .iter()
                .copied()
                .filter(|c| t.colonnes.contains(c))
                .collect()
        };
        if cols.is_empty() {
            return Vec::new();
        }
        // Valeurs affichées de chaque ligne non vide.
        let lignes: Vec<(u32, Vec<String>)> = t
            .lignes
            .iter()
            .filter_map(|&r| {
                let v: Vec<String> = cols
                    .iter()
                    .map(|&c| self.display(sheet, CellRef::new(r, c)).trim().to_string())
                    .collect();
                v.iter().any(|s| !s.is_empty()).then_some((r, v))
            })
            .collect();
        let exacte = |v: &[String]| -> String {
            v.iter()
                .map(|s| s.to_lowercase())
                .collect::<Vec<_>>()
                .join("\u{1f}")
        };
        let mut groupes: Vec<DuplicateGroup> = Vec::new();
        let mut par_cle: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, (_, v)) in lignes.iter().enumerate() {
            par_cle.entry(exacte(v)).or_default().push(i);
        }
        // Union-find sur les lignes (exactes, puis floues).
        let mut parent: Vec<usize> = (0..lignes.len()).collect();
        fn racine(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        let unir = |p: &mut Vec<usize>, a: usize, b: usize| {
            let (ra, rb) = (racine(p, a), racine(p, b));
            if ra != rb {
                p[ra.max(rb)] = ra.min(rb);
            }
        };
        for v in par_cle.values() {
            for w in v.windows(2) {
                unir(&mut parent, w[0], w[1]);
            }
        }
        let mut sim_min: HashMap<usize, f64> = HashMap::new();
        if fuzzy {
            let floues: Vec<Vec<char>> = lignes
                .iter()
                .map(|(_, v)| {
                    v.iter()
                        .map(|s| forme_floue(s))
                        .collect::<Vec<_>>()
                        .join("|")
                        .chars()
                        .collect()
                })
                .collect();
            let nombres: Vec<Vec<Option<f64>>> = lignes
                .iter()
                .map(|(r, _)| {
                    cols.iter()
                        .map(|&c| self.value(sheet, CellRef::new(*r, c)).as_number())
                        .collect()
                })
                .collect();
            // Voisinage trié (clé et clé retournée), fenêtre de 10.
            let mut ordres: Vec<Vec<usize>> = Vec::new();
            let mut o: Vec<usize> = (0..lignes.len()).collect();
            o.sort_by(|&a, &b| floues[a].cmp(&floues[b]));
            ordres.push(o.clone());
            o.sort_by(|&a, &b| floues[a].iter().rev().cmp(floues[b].iter().rev()));
            ordres.push(o);
            for o in &ordres {
                for (p, &i) in o.iter().enumerate() {
                    for &j in o.iter().skip(p + 1).take(10) {
                        if racine(&mut parent, i) == racine(&mut parent, j) {
                            continue;
                        }
                        // Les nombres doivent concorder (à 0,5 % près).
                        let nombres_ok =
                            nombres[i]
                                .iter()
                                .zip(&nombres[j])
                                .all(|(a, b)| match (a, b) {
                                    (Some(a), Some(b)) => {
                                        (a - b).abs() <= 0.005 * a.abs().max(b.abs())
                                    }
                                    _ => true,
                                });
                        if !nombres_ok {
                            continue;
                        }
                        let (a, b) = (&floues[i], &floues[j]);
                        let long = a.len().max(b.len());
                        let max = (long / 10).max(usize::from(long >= 4));
                        let d = distance(a, b, max);
                        if d <= max {
                            // Ressemblance des textes d'origine (casse et accents compris).
                            let (ea, eb): (Vec<char>, Vec<char>) = (
                                exacte(&lignes[i].1).chars().collect(),
                                exacte(&lignes[j].1).chars().collect(),
                            );
                            let le = ea.len().max(eb.len()).max(1);
                            let de = distance(&ea, &eb, le);
                            let s = 1.0 - de as f64 / le as f64;
                            unir(&mut parent, i, j);
                            let r = racine(&mut parent, i);
                            let e = sim_min.entry(r).or_insert(1.0);
                            *e = e.min(s);
                        }
                    }
                }
            }
        }
        let mut par_racine: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..lignes.len() {
            let r = racine(&mut parent, i);
            par_racine.entry(r).or_default().push(i);
        }
        for (r, membres) in par_racine {
            if membres.len() < 2 {
                continue;
            }
            let premiere = exacte(&lignes[membres[0]].1);
            let exact = membres.iter().all(|&i| exacte(&lignes[i].1) == premiere);
            let sample: String = lignes[membres[0]].1.join(" | ").chars().take(80).collect();
            groupes.push(DuplicateGroup {
                rows: membres.iter().map(|&i| lignes[i].0).collect(),
                exact,
                similarity: if exact {
                    1.0
                } else {
                    sim_min.get(&r).copied().unwrap_or(0.9)
                },
                sample,
            });
        }
        groupes.sort_by_key(|g| g.rows[0]);
        groupes
    }
}

fn nombre(x: f64) -> String {
    format_general(x)
}

fn aberrantes(
    wb: &Workbook,
    sheet: usize,
    titre: &str,
    nombres: &[(CellRef, f64)],
    out: &mut Vec<Anomaly>,
) {
    if nombres.len() < 8 {
        return;
    }
    let v: Vec<f64> = nombres.iter().map(|p| p.1).collect();
    let mut tri = v.clone();
    let med = mediane(&mut tri);
    let s = echelle_robuste(&v, med);
    if s.is_nan() || s <= 0.0 || !s.is_finite() {
        return;
    }
    let mut comptes: HashMap<u64, usize> = HashMap::new();
    for x in &v {
        *comptes.entry(x.to_bits()).or_default() += 1;
    }
    let normales: Vec<f64> = v
        .iter()
        .copied()
        .filter(|x| ((x - med) / s).abs() <= 3.5)
        .collect();
    // Trop de valeurs « aberrantes » : deux régimes (palier, mélange), pas des erreurs.
    if (v.len() - normales.len()) * 4 > v.len() {
        return;
    }
    let (lo, hi) = normales
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(*x), b.max(*x))
        });
    for &(at, x) in nombres {
        let z = (x - med) / s;
        if z.abs() <= 3.5
            || comptes.get(&x.to_bits()).copied().unwrap_or(0) > nombres.len() / 10 + 1
        {
            continue;
        }
        let affiche = wb.display(sheet, at);
        // Erreur de virgule : rapport proche d'une puissance de dix.
        let virgule = (med > 0.0 && x > 0.0)
            .then(|| (x / med).log10())
            .and_then(|l| {
                let k = l.round();
                ((1.0..=4.0).contains(&k.abs()) && (l - k).abs() < 0.2 && k > 0.0).then_some(k)
            });
        let score = (z.abs() / 10.0).min(1.0);
        match virgule {
            Some(k) => out.push(Anomaly {
                kind: AnomalyKind::DecimalShift,
                cell: at,
                column: titre.to_string(),
                value: affiche,
                expected: nombre(med),
                detail: nombre(10f64.powi(k as i32)),
                score: score.max(0.8),
                related: Vec::new(),
            }),
            None => out.push(Anomaly {
                kind: AnomalyKind::Outlier,
                cell: at,
                column: titre.to_string(),
                value: affiche,
                expected: if lo.is_finite() {
                    nombre(lo)
                } else {
                    nombre(med)
                },
                detail: if hi.is_finite() {
                    nombre(hi)
                } else {
                    nombre(med)
                },
                score,
                related: Vec::new(),
            }),
        }
    }
}

fn sauts(
    wb: &Workbook,
    sheet: usize,
    titre: &str,
    nombres: &[(CellRef, f64)],
    date_triee: bool,
    out: &mut Vec<Anomaly>,
) {
    let v: Vec<f64> = nombres.iter().map(|p| p.1).collect();
    let n = v.len();
    // Une série : autocorrélation d'ordre 1 marquée, ou dates triées à côté.
    let moy = v.iter().sum::<f64>() / n as f64;
    let var: f64 = v.iter().map(|x| (x - moy).powi(2)).sum();
    let ac = if var > 0.0 {
        (1..n).map(|i| (v[i] - moy) * (v[i - 1] - moy)).sum::<f64>() / var
    } else {
        0.0
    };
    if !(date_triee || ac > 0.5) {
        return;
    }
    let d: Vec<f64> = (1..n).map(|i| v[i] - v[i - 1]).collect();
    let mut tri = d.clone();
    let med = mediane(&mut tri);
    let s = echelle_robuste(&d, med);
    let mut abs: Vec<f64> = d.iter().map(|x| x.abs()).collect();
    let habituel = mediane(&mut abs);
    if s.is_nan() || s <= 0.0 || !s.is_finite() {
        return;
    }
    for i in 0..d.len() {
        let z = (d[i] - med) / s;
        if z.abs() <= 6.0 || d[i].abs() <= 3.0 * habituel {
            continue;
        }
        let (avant, apres) = (nombres[i], nombres[i + 1]);
        // Un pic isolé (aller-retour) est une valeur aberrante, déjà signalée.
        if out.iter().any(|a| a.cell == apres.0 || a.cell == avant.0) {
            continue;
        }
        if let Some(&suivant) = d.get(i + 1)
            && suivant.signum() != d[i].signum()
            && suivant.abs() > 0.5 * d[i].abs()
        {
            continue;
        }
        out.push(Anomaly {
            kind: AnomalyKind::Jump,
            cell: apres.0,
            column: titre.to_string(),
            value: wb.display(sheet, apres.0),
            expected: wb.display(sheet, avant.0),
            detail: nombre(habituel),
            score: (z.abs() / 20.0).min(1.0),
            related: vec![avant.0],
        });
    }
}

fn dates_desordre(
    wb: &Workbook,
    sheet: usize,
    titre: &str,
    nombres: &[(CellRef, f64)],
    out: &mut Vec<Anomaly>,
) {
    if nombres.len() < 4 {
        return;
    }
    let (mut monte, mut descend) = (0usize, 0usize);
    for w in nombres.windows(2) {
        if w[1].1 > w[0].1 {
            monte += 1;
        } else if w[1].1 < w[0].1 {
            descend += 1;
        }
    }
    // Dates presque triées (dans l'ordre croissant) seulement.
    if monte < 3 || monte * 10 < (monte + descend) * 7 || descend == 0 {
        return;
    }
    for w in nombres.windows(2) {
        if w[1].1 < w[0].1 {
            out.push(Anomaly {
                kind: AnomalyKind::DateOrder,
                cell: w[1].0,
                column: titre.to_string(),
                value: wb.display(sheet, w[1].0),
                expected: wb.display(sheet, w[0].0),
                detail: String::new(),
                score: 0.6,
                related: vec![w[0].0],
            });
        }
    }
}

fn fautes(titre: &str, textes: &[(CellRef, String)], out: &mut Vec<Anomaly>) {
    // Variantes de casse ou d'espaces.
    let mut par_forme: HashMap<String, Vec<(CellRef, &str)>> = HashMap::new();
    for (at, s) in textes {
        par_forme
            .entry(forme_casse(s))
            .or_default()
            .push((*at, s.as_str()));
    }
    for groupe in par_forme.values() {
        let mut comptes: HashMap<&str, usize> = HashMap::new();
        for (_, s) in groupe {
            *comptes.entry(s).or_default() += 1;
        }
        if comptes.len() < 2 {
            continue;
        }
        let (dominante, n_dom) = comptes
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(s, n)| (*s, *n))
            .unwrap_or(("", 0));
        let cellule_dom = groupe.iter().find(|(_, s)| *s == dominante).map(|g| g.0);
        for (at, s) in groupe {
            if *s != dominante && comptes.get(s).copied().unwrap_or(0) < n_dom.max(2) {
                out.push(Anomaly {
                    kind: AnomalyKind::Variant,
                    cell: *at,
                    column: titre.to_string(),
                    value: s.to_string(),
                    expected: dominante.to_string(),
                    detail: n_dom.to_string(),
                    score: 0.4,
                    related: cellule_dom.into_iter().collect(),
                });
            }
        }
    }
    // Valeurs rares proches d'une valeur fréquente.
    let mut comptes: HashMap<String, (usize, CellRef, String)> = HashMap::new();
    for (at, s) in textes {
        let e = comptes
            .entry(forme_casse(s))
            .or_insert((0, *at, s.trim().to_string()));
        e.0 += 1;
    }
    if comptes.len() > 5000 {
        return;
    }
    let total = textes.len();
    let frequentes: Vec<(Vec<char>, usize, CellRef, String)> = comptes
        .iter()
        .filter(|(_, (n, _, _))| *n >= 3 && *n * 50 >= total)
        .map(|(k, (n, c, s))| (forme_floue(k).chars().collect(), *n, *c, s.clone()))
        .collect();
    if frequentes.is_empty() {
        return;
    }
    for (at, s) in textes {
        let k = forme_casse(s);
        if comptes.get(&k).map_or(0, |e| e.0) != 1 {
            continue;
        }
        let f: Vec<char> = forme_floue(&k).chars().collect();
        if f.len() < 4 {
            continue;
        }
        let max = if f.len() <= 7 { 1 } else { 2 };
        let proche = frequentes
            .iter()
            .filter_map(|(g, n, c, orig)| {
                let d = distance(&f, g, max);
                (d <= max).then_some((d, *n, *c, orig))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        if let Some((_, n, c, orig)) = proche {
            out.push(Anomaly {
                kind: AnomalyKind::Typo,
                cell: *at,
                column: titre.to_string(),
                value: s.trim().to_string(),
                expected: orig.clone(),
                detail: n.to_string(),
                score: 0.7,
                related: vec![c],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feuille(lignes: &[&[&str]]) -> Workbook {
        let mut wb = Workbook::new();
        for (r, l) in lignes.iter().enumerate() {
            for (c, v) in l.iter().enumerate() {
                wb.set_input(0, CellRef::new(r as u32, c as u32), v);
            }
        }
        wb
    }

    fn tout() -> Range {
        Range::parse("A1:Z1000").unwrap()
    }

    #[test]
    fn distance_d_edition() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(distance(&c("paris"), &c("pairs"), 3), 1);
        assert_eq!(distance(&c("lyon"), &c("lyon"), 1), 0);
        assert_eq!(distance(&c("marseille"), &c("marseile"), 2), 1);
        assert_eq!(distance(&c("abc"), &c("xyzuvw"), 2), 3);
        assert_eq!(distance(&c(""), &c("ab"), 5), 2);
        assert_eq!(
            forme_floue("  Élodie-Marie  DUPONT. "),
            "elodie marie dupont"
        );
    }

    #[test]
    fn valeurs_aberrantes_et_virgule() {
        let mut l: Vec<Vec<String>> = vec![vec!["Client".into(), "Montant".into()]];
        let montants = [
            "120", "135", "128", "119", "141", "1250", "126", "133", "122", "-900", "130", "127",
        ];
        for (i, m) in montants.iter().enumerate() {
            l.push(vec![format!("C{i}"), m.to_string()]);
        }
        let refs: Vec<Vec<&str>> = l
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect();
        let lignes: Vec<&[&str]> = refs.iter().map(Vec::as_slice).collect();
        let wb = feuille(&lignes);
        let a = wb.detect_anomalies(0, tout());
        let virgule = a
            .iter()
            .find(|x| x.kind == AnomalyKind::DecimalShift)
            .unwrap();
        assert_eq!(virgule.cell, CellRef::parse("B7").unwrap());
        assert_eq!(virgule.column, "Montant");
        assert!(
            virgule.explanation().contains("10 fois"),
            "{}",
            virgule.explanation()
        );
        let ab = a.iter().find(|x| x.kind == AnomalyKind::Outlier).unwrap();
        assert_eq!(ab.cell, CellRef::parse("B11").unwrap());
        assert_eq!(a.len(), 2, "{a:#?}");
        for l in Lang::ALL {
            for x in &a {
                let e = x.explanation_in(l);
                assert!(!e.is_empty());
                if l != Lang::Fr {
                    assert_ne!(e, x.explanation(), "{l:?}");
                }
            }
        }
    }

    #[test]
    fn dates_sauts_et_fautes() {
        let villes = [
            "Paris", "Lyon", "Paris", "Lyon", "Pairs", "Paris", "Lyon", "lyon ", "Paris", "Lyon",
        ];
        let mut l: Vec<Vec<String>> = vec![vec!["Date".into(), "Ville".into(), "Stock".into()]];
        for (i, ville) in villes.iter().enumerate() {
            let jour = if i == 6 { 2 } else { i + 1 };
            let stock = if i < 7 { 100 + i } else { 500 + i };
            l.push(vec![
                format!("{jour:02}/03/2026"),
                ville.to_string(),
                stock.to_string(),
            ]);
        }
        let refs: Vec<Vec<&str>> = l
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect();
        let lignes: Vec<&[&str]> = refs.iter().map(Vec::as_slice).collect();
        let wb = feuille(&lignes);
        let a = wb.detect_anomalies(0, tout());
        let genres: Vec<(AnomalyKind, String)> =
            a.iter().map(|x| (x.kind, x.cell.name())).collect();
        assert!(
            genres.contains(&(AnomalyKind::Typo, "B6".into())),
            "{genres:?}"
        );
        assert!(
            genres.contains(&(AnomalyKind::Variant, "B9".into())),
            "{genres:?}"
        );
        assert!(
            genres.contains(&(AnomalyKind::DateOrder, "A8".into())),
            "{genres:?}"
        );
        assert!(
            genres.contains(&(AnomalyKind::Jump, "C9".into())),
            "{genres:?}"
        );
        let faute = a.iter().find(|x| x.kind == AnomalyKind::Typo).unwrap();
        assert_eq!(faute.expected, "Paris");
        assert_eq!(
            faute.explanation_in(Lang::En),
            "“Pairs” looks like “Paris” (4 times in the column): a typo?"
        );
    }

    #[test]
    fn doublons() {
        let wb = feuille(&[
            &["Nom", "Ville", "Montant"],
            &["Dupont", "Paris", "100"],
            &["Martin", "Lyon", "200"],
            &["dupont", "Paris", "100"],
            &["Durand", "Nantes", "50"],
            &["Martín", "Lyon.", "200"],
            &["Marten", "Lyon", "999"],
        ]);
        let g = wb.find_duplicates(0, tout(), &[], false);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].rows, vec![1, 3]);
        assert!(g[0].exact);
        assert_eq!(
            g[0].explanation(),
            "Lignes identiques : 2, 4 (« Dupont | Paris | 100 »)"
        );
        assert!(
            g[0].explanation_in(Lang::De)
                .starts_with("Identische Zeilen")
        );
        let g = wb.find_duplicates(0, tout(), &[], true);
        assert_eq!(g.len(), 2, "{g:?}");
        assert_eq!(g[1].rows, vec![2, 5]);
        assert!(!g[1].exact && g[1].similarity < 1.0);
        // Sur la seule colonne Ville : Paris ×2, Lyon ×2 (exact).
        let g = wb.find_duplicates(0, tout(), &[1], false);
        assert_eq!(g.len(), 2);
        assert_eq!(g[1].rows, vec![2, 6]);
    }

    #[test]
    fn jamais_de_panique() {
        let mut graine = 3u64;
        let mut alea = || {
            graine ^= graine << 13;
            graine ^= graine >> 7;
            graine ^= graine << 17;
            graine
        };
        let morceaux = [
            "",
            "0",
            "-1",
            "1e300",
            "abc",
            "Abc ",
            "é",
            "01/01/2026",
            "31/12/1999",
            "=1/0",
            "=A1",
            "VRAI",
            "12,5 %",
            "😀",
            "  ",
            "x".repeat(300).leak(),
            "12 €",
        ];
        for _ in 0..40 {
            let mut wb = Workbook::new();
            for _ in 0..(alea() % 60) {
                let r = (alea() % 25) as u32;
                let c = (alea() % 4) as u32;
                let v = morceaux[(alea() % morceaux.len() as u64) as usize];
                wb.set_input(0, CellRef::new(r, c), v);
            }
            let r = Range::new(
                CellRef::new((alea() % 3) as u32, 0),
                CellRef::new((alea() % 40) as u32, (alea() % 6) as u32),
            );
            for a in wb.detect_anomalies(0, r) {
                for l in Lang::ALL {
                    let _ = a.explanation_in(l);
                }
            }
            for fuzzy in [false, true] {
                for g in wb.find_duplicates(0, r, &[(alea() % 5) as u32], fuzzy) {
                    assert!(g.rows.len() >= 2);
                    let _ = g.explanation_in(Lang::It);
                }
            }
            let _ = wb.detect_anomalies(7, r);
        }
    }
}
