//! « Feuille de prévision » (comme Données → Feuille de prévision d'Excel) : à
//! partir d'une chronologie et de ses valeurs, une nouvelle feuille avec le
//! tableau historique, la prévision `PREVISION.ETS`, ses bornes de confiance et
//! un graphique en courbes.

use crate::format::{CellFormat, NumberFormat};
use crate::i18n::{loc, message_in};
use crate::prevision::{Ets, PrevErreur, serie_reguliere};
use crate::refs::{CellRef, Range, col_name};
use crate::value::Value;
use crate::workbook::{SheetChart, Workbook};
use varium_core::Lang;

/// Horizon maximal d'une prévision (en pas de la chronologie).
pub const MAX_FORECAST_HORIZON: usize = 10_000;

/// Réglages d'une feuille de prévision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForecastOptions {
    /// Nombre de pas à prévoir après la dernière date.
    pub horizon: usize,
    /// Niveau de confiance des bornes (0,95 par défaut).
    pub confidence: f64,
    /// Saison : `None` détectée automatiquement, `Some(1)` aucune, `Some(m)` imposée.
    pub seasonality: Option<usize>,
    /// Langue des titres écrits dans la feuille.
    pub lang: Lang,
}

impl Default for ForecastOptions {
    fn default() -> Self {
        ForecastOptions {
            horizon: 12,
            confidence: 0.95,
            seasonality: None,
            lang: Lang::Fr,
        }
    }
}

/// Une ligne du tableau de prévision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForecastRow {
    /// Date (numéro de série) ou rang dans la chronologie.
    pub time: f64,
    /// Valeur historique (vide pour les dates prévues).
    pub value: Option<f64>,
    /// Prévision (la dernière valeur historique est reprise, pour relier les courbes).
    pub forecast: Option<f64>,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
}

/// Le tableau de prévision et le modèle ajusté.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastReport {
    pub rows: Vec<ForecastRow>,
    /// Saison retenue (1 : aucune).
    pub season: usize,
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    /// La chronologie est faite de dates.
    pub dates: bool,
    /// Feuille créée par [`Workbook::forecast_sheet`] (sinon `None`).
    pub sheet: Option<usize>,
    /// Plage du tableau dans la feuille créée (en-têtes compris), pour un graphique.
    pub table: Option<Range>,
}

/// Pourquoi la prévision est impossible.
#[derive(Debug, Clone, PartialEq)]
pub enum ForecastError {
    /// Feuille inconnue ou plage de plus de deux colonnes.
    InvalidRange,
    /// Moins de trois valeurs numériques.
    TooFewPoints,
    /// Une date de la chronologie n'est pas un nombre.
    NotNumeric(CellRef),
    /// Dates qui ne suivent pas un pas régulier.
    IrregularTimeline,
    /// Horizon nul ou trop grand.
    InvalidHorizon,
}

impl ForecastError {
    /// Explication en français.
    pub fn message(&self) -> String {
        match self {
            ForecastError::InvalidRange => {
                "Choisissez une ou deux colonnes : les dates (facultatives) puis les valeurs".into()
            }
            ForecastError::TooFewPoints => "Il faut au moins trois valeurs pour prévoir".into(),
            ForecastError::NotNumeric(c) => {
                format!("La date de {} n'est pas un nombre ni une date", c.name())
            }
            ForecastError::IrregularTimeline => {
                "Les dates doivent avancer d'un pas régulier (jour, mois…)".into()
            }
            ForecastError::InvalidHorizon => {
                format!("L'horizon doit aller de 1 à {MAX_FORECAST_HORIZON}")
            }
        }
    }

    /// Explication dans la langue donnée.
    pub fn message_in(&self, lang: Lang) -> String {
        message_in(lang, &self.message())
    }
}

impl std::fmt::Display for ForecastError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Données lues dans la plage.
struct Donnees {
    temps: Vec<f64>,
    valeurs: Vec<f64>,
    titre_temps: String,
    titre_valeurs: String,
    dates: bool,
    format_valeurs: CellFormat,
}

impl Workbook {
    fn lire_prevision(&self, sheet: usize, range: Range) -> Result<Donnees, ForecastError> {
        if sheet >= self.sheets.len() || range.cols() > 2 || range.rows() > 1_000_000 {
            return Err(ForecastError::InvalidRange);
        }
        let (rows, _) = self.used_size(sheet);
        let fin = range
            .end
            .row
            .min(rows.saturating_sub(1))
            .max(range.start.row);
        let deux = range.cols() == 2;
        let col_v = range.end.col;
        let col_t = range.start.col;
        let mut d = Donnees {
            temps: Vec::new(),
            valeurs: Vec::new(),
            titre_temps: String::new(),
            titre_valeurs: String::new(),
            dates: false,
            format_valeurs: CellFormat::default(),
        };
        let mut debut = range.start.row;
        // En-tête : une première ligne dont la valeur n'est pas un nombre.
        if !matches!(
            self.value(sheet, CellRef::new(debut, col_v)),
            Value::Number(_)
        ) {
            d.titre_valeurs = self.display(sheet, CellRef::new(debut, col_v));
            if deux {
                d.titre_temps = self.display(sheet, CellRef::new(debut, col_t));
            }
            debut += 1;
        }
        let mut rang = 0.0;
        for row in debut..=fin {
            let cv = CellRef::new(row, col_v);
            let v = match self.value(sheet, cv) {
                Value::Number(n) if n.is_finite() => Some(n),
                _ => None,
            };
            rang += 1.0;
            let t = if deux {
                let ct = CellRef::new(row, col_t);
                match self.value(sheet, ct) {
                    Value::Number(n) if n.is_finite() => {
                        if self.format(sheet, ct).number == NumberFormat::Date {
                            d.dates = true;
                        }
                        n
                    }
                    Value::Empty if v.is_none() => continue,
                    _ => return Err(ForecastError::NotNumeric(ct)),
                }
            } else {
                rang
            };
            if let Some(v) = v {
                if d.valeurs.is_empty() {
                    d.format_valeurs = self.format(sheet, cv);
                }
                d.temps.push(t);
                d.valeurs.push(v);
            }
        }
        if d.valeurs.len() < 3 {
            return Err(ForecastError::TooFewPoints);
        }
        Ok(d)
    }

    /// Le tableau de prévision, sans rien modifier : historique puis `horizon`
    /// dates prévues avec leurs bornes. La plage tient en une colonne (les
    /// valeurs) ou deux (les dates puis les valeurs), en-tête facultatif.
    pub fn forecast_table(
        &self,
        sheet: usize,
        range: Range,
        options: &ForecastOptions,
    ) -> Result<ForecastReport, ForecastError> {
        if options.horizon == 0 || options.horizon > MAX_FORECAST_HORIZON {
            return Err(ForecastError::InvalidHorizon);
        }
        let d = self.lire_prevision(sheet, range)?;
        let (serie, debut, pas) =
            serie_reguliere(&d.valeurs, &d.temps, true, 1).map_err(|e| match e {
                PrevErreur::Nombre | PrevErreur::Taille => ForecastError::IrregularTimeline,
                _ => ForecastError::TooFewPoints,
            })?;
        let modele = Ets::fit(&serie, options.seasonality).ok_or(ForecastError::TooFewPoints)?;
        let niveau = if options.confidence > 0.0 && options.confidence < 1.0 {
            options.confidence
        } else {
            0.95
        };
        let mut rows: Vec<ForecastRow> = d
            .temps
            .iter()
            .zip(&d.valeurs)
            .map(|(t, v)| ForecastRow {
                time: *t,
                value: Some(*v),
                forecast: None,
                lower: None,
                upper: None,
            })
            .collect();
        rows.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(der) = rows.last_mut() {
            der.forecast = der.value;
            der.lower = der.value;
            der.upper = der.value;
        }
        let fin = debut + pas * (serie.len() - 1) as f64;
        for h in 1..=options.horizon {
            let p = modele.forecast(h as f64);
            let c = modele.confidence(h as f64, niveau);
            rows.push(ForecastRow {
                time: fin + pas * h as f64,
                value: None,
                forecast: Some(p),
                lower: Some(p - c),
                upper: Some(p + c),
            });
        }
        Ok(ForecastReport {
            rows,
            season: modele.season,
            alpha: modele.alpha,
            beta: modele.beta,
            gamma: modele.gamma,
            dates: d.dates,
            sheet: None,
            table: None,
        })
    }

    /// Crée une feuille « Prévisions » : chronologie, valeurs, prévision
    /// (`=PREVISION.ETS(…)`), bornes inférieure et supérieure
    /// (`PREVISION.ETS.CONFINT`) et un graphique en courbes. Renvoie le tableau
    /// calculé et l'index de la nouvelle feuille.
    pub fn forecast_sheet(
        &mut self,
        sheet: usize,
        range: Range,
        options: &ForecastOptions,
    ) -> Result<ForecastReport, ForecastError> {
        let mut rapport = self.forecast_table(sheet, range, options)?;
        let d = self.lire_prevision(sheet, range)?;
        let lang = options.lang;
        let cible = self.add_sheet();
        let base = loc(lang, "Prévisions");
        let mut k = 1;
        while !self.rename_sheet(
            cible,
            &if k == 1 {
                base.to_string()
            } else {
                format!("{base} {k}")
            },
        ) {
            k += 1;
            if k > 1000 {
                break;
            }
        }
        let titres = [
            if d.titre_temps.is_empty() {
                loc(lang, "Chronologie").to_string()
            } else {
                d.titre_temps.clone()
            },
            if d.titre_valeurs.is_empty() {
                loc(lang, "Valeurs").to_string()
            } else {
                d.titre_valeurs.clone()
            },
            loc(lang, "Prévision").to_string(),
            loc(lang, "Limite inférieure").to_string(),
            loc(lang, "Limite supérieure").to_string(),
        ];
        let gras = CellFormat {
            bold: true,
            fill: Some([221, 235, 247]),
            ..CellFormat::default()
        };
        for (c, t) in titres.iter().enumerate() {
            let at = CellRef::new(0, c as u32);
            self.set_input(cible, at, &format!("'{t}"));
            self.set_format(cible, at, gras);
        }
        let n_hist = rapport.rows.iter().filter(|r| r.value.is_some()).count();
        let der = n_hist as u32; // ligne (0-based) de la dernière valeur historique
        let plage = |c: u32| format!("${0}$2:${0}${1}", col_name(c), der + 1);
        let saison = match options.seasonality {
            None => 1,
            Some(1) | Some(0) => 0,
            Some(m) => m,
        };
        let niveau = if options.confidence > 0.0 && options.confidence < 1.0 {
            options.confidence
        } else {
            0.95
        };
        let fmt_t = CellFormat {
            number: if d.dates {
                NumberFormat::Date
            } else {
                NumberFormat::General
            },
            ..CellFormat::default()
        };
        let fmt_v = CellFormat {
            bold: false,
            fill: None,
            ..d.format_valeurs
        };
        for (i, r) in rapport.rows.iter().enumerate() {
            let row = i as u32 + 1;
            let a = CellRef::new(row, 0);
            self.set_input(cible, a, &crate::solveur::saisie_nombre(r.time));
            self.set_format(cible, a, fmt_t);
            if let Some(v) = r.value {
                self.set_input(
                    cible,
                    CellRef::new(row, 1),
                    &crate::solveur::saisie_nombre(v),
                );
            }
            if row == der {
                for c in 2..5 {
                    self.set_input(cible, CellRef::new(row, c), &format!("=B{}", row + 1));
                }
            } else if r.value.is_none() {
                let prev = format!(
                    "PREVISION.ETS(A{};{};{};{saison};1)",
                    row + 1,
                    plage(1),
                    plage(0)
                );
                let ic = format!(
                    "PREVISION.ETS.CONFINT(A{};{};{};{niveau};{saison};1)",
                    row + 1,
                    plage(1),
                    plage(0)
                );
                self.set_input(cible, CellRef::new(row, 2), &format!("={prev}"));
                self.set_input(cible, CellRef::new(row, 3), &format!("=C{}-{ic}", row + 1));
                self.set_input(cible, CellRef::new(row, 4), &format!("=C{}+{ic}", row + 1));
            }
            for c in 1..5 {
                self.set_format(cible, CellRef::new(row, c), fmt_v);
            }
        }
        let fin = rapport.rows.len() as u32;
        let table = Range::new(CellRef::new(0, 0), CellRef::new(fin, 4));
        let sh = &mut self.sheets[cible];
        sh.frozen_rows = 1;
        for c in 0..5 {
            sh.col_widths.insert(c, 130.0);
        }
        sh.charts.push(SheetChart {
            kind: "courbes".into(),
            range: table,
            title: loc(lang, "Prévisions").to_string(),
        });
        self.invalidate();
        rapport.sheet = Some(cible);
        rapport.table = Some(table);
        Ok(rapport)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feuille_de_prevision() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellRef::new(0, 0), "Mois");
        wb.set_input(0, CellRef::new(0, 1), "Ventes");
        let motif = [10.0, -5.0, 3.0, -8.0];
        for t in 0..24u32 {
            wb.set_input(
                0,
                CellRef::new(t + 1, 0),
                &format!("{:02}/01/2026", t % 28 + 1),
            );
            let v = 100.0 + 2.0 * f64::from(t) + motif[t as usize % 4];
            wb.set_input(0, CellRef::new(t + 1, 1), &v.to_string());
        }
        let r = Range::parse("A1:B25").unwrap();
        let opts = ForecastOptions {
            horizon: 8,
            ..ForecastOptions::default()
        };
        let rep = wb.forecast_sheet(0, r, &opts).unwrap();
        assert!(rep.dates);
        assert_eq!(rep.season, 4);
        assert_eq!(rep.rows.len(), 24 + 8);
        let s = rep.sheet.unwrap();
        assert_eq!(wb.sheets[s].name, "Prévisions");
        assert_eq!(wb.sheets[s].charts.len(), 1);
        assert_eq!(wb.display(s, CellRef::new(0, 1)), "Ventes");
        // Les formules de la feuille redonnent le tableau calculé.
        for (i, row) in rep.rows.iter().enumerate().skip(24) {
            let c = wb
                .value(s, CellRef::new(i as u32 + 1, 2))
                .as_number()
                .unwrap();
            assert!((c - row.forecast.unwrap()).abs() < 1e-6, "{i}: {c} {row:?}");
            let attendu = 100.0 + 2.0 * i as f64 + motif[i % 4];
            assert!((c - attendu).abs() < 1e-6, "{i}: {c} {attendu}");
            let lo = wb
                .value(s, CellRef::new(i as u32 + 1, 3))
                .as_number()
                .unwrap();
            assert!(lo <= c + 1e-9);
        }
        assert_eq!(wb.display(s, CellRef::new(25, 0)), "25/01/2026");
        // Une seconde fois : un autre nom.
        let rep2 = wb.forecast_sheet(0, r, &opts).unwrap();
        assert_eq!(wb.sheets[rep2.sheet.unwrap()].name, "Prévisions 2");
    }

    #[test]
    fn erreurs() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellRef::new(0, 0), "1");
        wb.set_input(0, CellRef::new(1, 0), "2");
        let o = ForecastOptions::default();
        assert_eq!(
            wb.forecast_table(0, Range::parse("A1:A2").unwrap(), &o),
            Err(ForecastError::TooFewPoints)
        );
        assert_eq!(
            wb.forecast_table(0, Range::parse("A1:C9").unwrap(), &o),
            Err(ForecastError::InvalidRange)
        );
        assert_eq!(
            wb.forecast_table(3, Range::parse("A1:A9").unwrap(), &o),
            Err(ForecastError::InvalidRange)
        );
        let mut o0 = o;
        o0.horizon = 0;
        assert_eq!(
            wb.forecast_table(0, Range::parse("A1:A9").unwrap(), &o0),
            Err(ForecastError::InvalidHorizon)
        );
        for (t, v) in [("1", "5"), ("2", "6"), ("x", "7"), ("4", "8")]
            .iter()
            .enumerate()
        {
            wb.set_input(0, CellRef::new(t as u32, 2), v.0);
            wb.set_input(0, CellRef::new(t as u32, 3), v.1);
        }
        assert_eq!(
            wb.forecast_table(0, Range::parse("C1:D4").unwrap(), &o),
            Err(ForecastError::NotNumeric(CellRef::new(2, 2)))
        );
        wb.set_input(0, CellRef::new(2, 2), "3.7");
        assert_eq!(
            wb.forecast_table(0, Range::parse("C1:D4").unwrap(), &o),
            Err(ForecastError::IrregularTimeline)
        );
        // Une colonne seule : rang 1, 2, 3…
        wb.set_input(0, CellRef::new(2, 0), "3");
        let r = wb
            .forecast_table(0, Range::parse("A1:A3").unwrap(), &o)
            .unwrap();
        assert_eq!(r.rows.len(), 3 + 12);
        assert!(
            (r.rows[3].forecast.unwrap() - 4.0).abs() < 1e-6,
            "{:?}",
            r.rows[3]
        );
        for l in Lang::ALL {
            assert!(!ForecastError::TooFewPoints.message_in(l).is_empty());
        }
    }
}
