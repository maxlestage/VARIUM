//! « La colonne qui se présente » : quand on tape un intitulé connu en tête
//! d'une colonne (« Montant TTC », « Date », « Quantité », « Taux de TVA »…),
//! Varium propose d'un clic le format qui va avec et, quand les colonnes
//! voisines le permettent, la formule de la ligne recopiée sur toute la liste.
//!
//! Les intitulés sont reconnus dans les six langues de l'interface, sans tenir
//! compte de la casse ni des accents :
//! - **monétaire** : montant, prix, coût, total, HT, TTC, solde, amount, price,
//!   importe, Betrag, prezzo, valor, « € »… ;
//! - **date** : date, échéance, fecha, Datum, data, scadenza… ;
//! - **nombre entier** : quantité, qté, quantity, cantidad, Menge, quantità… ;
//! - **pourcentage** : taux, remise, %, rate, tasa, Satz, tasso, taxa… ;
//! - « TVA » seule (VAT, IVA, MwSt…) est un taux ou un montant selon les
//!   valeurs déjà tapées et les colonnes voisines.
//!
//! Formules proposées, quand la colonne est vide sur toute la liste :
//! - un **total de ligne** (« Total », « Montant ») à côté d'une quantité et
//!   d'un prix unitaire → `=B2*C2` ;
//! - un **TTC** à côté d'un HT et d'une TVA → `=B2*(1+C2)` si la TVA est un
//!   taux (`/100` s'il est tapé en « 20 »), `=B2+C2` si c'est un montant ;
//! - un **montant de TVA** à côté d'un HT et d'un taux → `=B2*C2`.
//!
//! Règles prudentes : l'intitulé est un texte court (six mots au plus), sans
//! nombre juste au-dessus ; la colonne ne contient aucun texte sous l'intitulé ;
//! un format déjà choisi n'est jamais remplacé ; un pourcentage n'est pas
//! proposé sur des valeurs tapées en « 20 » (elles deviendraient 2 000 %).

use crate::eval::is_formula;
use crate::format::{CellFormat, NumberFormat};
use crate::refs::{CellRef, MAX_COLS, MAX_ROWS, Range};
use crate::value::Value;
use crate::workbook::Workbook;

/// Lignes formatées en plus sous la liste, pour les prochaines saisies.
pub const MARGE_PRESENTEE: u32 = 20;

/// Longueur maximale d'une liste examinée (au-delà, on s'arrête).
const MAX_LIGNES: u32 = 10_000;

/// Largeur maximale de l'en-tête d'un tableau examiné.
const MAX_LARGEUR: u32 = 64;

/// Format proposé pour la colonne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatPresente {
    /// `1 234,50 €`.
    Monetaire,
    /// `15/03/2026`.
    Date,
    /// `1 234`.
    Entier,
    /// `20 %` (ou `5,5 %` si un taux tapé a une décimale).
    Pourcentage,
}

impl FormatPresente {
    /// Le format de nombre correspondant.
    pub fn number_format(self) -> NumberFormat {
        match self {
            FormatPresente::Monetaire => NumberFormat::Currency(2),
            FormatPresente::Date => NumberFormat::Date,
            FormatPresente::Entier => NumberFormat::Number(0),
            FormatPresente::Pourcentage => NumberFormat::Percent(0),
        }
    }
}

/// Calcul proposé pour chaque ligne de la liste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalculPresente {
    /// Total de ligne : quantité × prix unitaire.
    QuantiteFoisPrix { quantite: u32, prix: u32 },
    /// TTC depuis un HT et un taux de TVA (`centiemes` : taux tapé en « 20 »).
    TtcDepuisTaux { ht: u32, taux: u32, centiemes: bool },
    /// TTC depuis un HT et un montant de TVA.
    TtcDepuisMontant { ht: u32, tva: u32 },
    /// Montant de TVA depuis un HT et un taux.
    TvaDepuisTaux { ht: u32, taux: u32, centiemes: bool },
}

impl CalculPresente {
    /// Formule de la ligne `row`, à placer dans la colonne de l'intitulé.
    pub fn formule(self, row: u32) -> String {
        let c = |col: u32| CellRef::new(row, col).to_string();
        let taux = |col: u32, centiemes: bool| {
            if centiemes {
                format!("{}/100", c(col))
            } else {
                c(col)
            }
        };
        match self {
            CalculPresente::QuantiteFoisPrix { quantite, prix } => {
                format!("={}*{}", c(quantite), c(prix))
            }
            CalculPresente::TtcDepuisTaux {
                ht,
                taux: t,
                centiemes,
            } => format!("={}*(1+{})", c(ht), taux(t, centiemes)),
            CalculPresente::TtcDepuisMontant { ht, tva } => format!("={}+{}", c(ht), c(tva)),
            CalculPresente::TvaDepuisTaux {
                ht,
                taux: t,
                centiemes,
            } => format!("={}*{}", c(ht), taux(t, centiemes)),
        }
    }

    fn sources(self) -> [u32; 2] {
        match self {
            CalculPresente::QuantiteFoisPrix { quantite, prix } => [quantite, prix],
            CalculPresente::TtcDepuisTaux { ht, taux, .. }
            | CalculPresente::TvaDepuisTaux { ht, taux, .. } => [ht, taux],
            CalculPresente::TtcDepuisMontant { ht, tva } => [ht, tva],
        }
    }
}

/// Ce que Varium propose pour une colonne dont on vient de taper l'intitulé.
#[derive(Clone, Debug, PartialEq)]
pub struct ColonnePresentee {
    /// Feuille et cellule de l'intitulé.
    pub sheet: usize,
    pub entete: CellRef,
    /// Texte de l'intitulé (tel que tapé).
    pub intitule: String,
    /// Format proposé et cellules concernées (sous l'intitulé).
    pub format: Option<(FormatPresente, Range)>,
    /// Calcul proposé et lignes concernées (première et dernière).
    pub calcul: Option<(CalculPresente, u32, u32)>,
}

impl ColonnePresentee {
    /// Formule de la première ligne (`=B2*C2`), pour l'annoncer.
    pub fn premiere_formule(&self) -> Option<String> {
        self.calcul.map(|(c, debut, _)| c.formule(debut))
    }

    /// Nombre de lignes qui recevront la formule.
    pub fn lignes_calcul(&self) -> u32 {
        self.calcul.map_or(0, |(_, a, b)| b - a + 1)
    }
}

/// Nature d'un intitulé reconnu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nature {
    Monetaire,
    Date,
    Entier,
    Pourcentage,
    /// « TVA » seule : taux ou montant, selon le contexte.
    Taxe,
}

/// Mots d'un intitulé, en minuscules, sans accents ni ponctuation (`%` et les
/// symboles monétaires restent des mots).
pub(crate) fn mots(texte: &str) -> Vec<String> {
    let mut plie = String::with_capacity(texte.len());
    for ch in texte.chars().flat_map(char::to_lowercase) {
        let c = match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ß' => 's',
            c if c.is_alphanumeric() => c,
            '%' | '€' | '$' | '£' => {
                plie.push(' ');
                plie.push(ch);
                ' '
            }
            _ => ' ',
        };
        plie.push(c);
    }
    plie.split_whitespace().map(str::to_string).collect()
}

pub(crate) fn contient(m: &[String], liste: &[&str]) -> bool {
    m.iter().any(|w| liste.contains(&w.as_str()))
}

/// Expression de plusieurs mots (`["hors", "taxe"]`) présente dans l'intitulé.
fn expression(m: &[String], exp: &[&str]) -> bool {
    m.windows(exp.len())
        .any(|w| w.iter().zip(exp).all(|(a, b)| a == b))
}

/// Montant sans ambiguïté : l'emporte sur un taux (« Montant de la remise »).
const MOTS_MONTANT: &[&str] = &[
    "montant", "amount", "importe", "betrag", "importo", "valor", "horaire", "hourly",
];

const MOTS_POURCENTAGE: &[&str] = &[
    "%",
    "taux",
    "pourcentage",
    "pourcent",
    "remise",
    "rate",
    "percent",
    "percentage",
    "pct",
    "discount",
    "tasa",
    "porcentaje",
    "descuento",
    "satz",
    "prozent",
    "prozentsatz",
    "rabatt",
    "tasso",
    "percentuale",
    "sconto",
    "aliquota",
    "taxa",
    "percentagem",
    "desconto",
];

const MOTS_DATE: &[&str] = &[
    "date",
    "jour",
    "echeance",
    "day",
    "deadline",
    "fecha",
    "dia",
    "vencimiento",
    "datum",
    "fallig",
    "falligkeit",
    "data",
    "giorno",
    "scadenza",
    "vencimento",
];

const MOTS_ENTIER: &[&str] = &[
    "quantite",
    "quantites",
    "qte",
    "qty",
    "quantity",
    "nb",
    "nbre",
    "units",
    "unites",
    "cantidad",
    "cant",
    "unidades",
    "menge",
    "anzahl",
    "stuck",
    "stueck",
    "quantita",
    "qta",
    "quantidade",
    "qtd",
    "qtde",
];

const MOTS_MONETAIRE: &[&str] = &[
    // fr
    "prix",
    "cout",
    "couts",
    "total",
    "ht",
    "ttc",
    "solde",
    "depense",
    "depenses",
    "recette",
    "recettes",
    "salaire",
    "budget",
    "tarif",
    "loyer",
    "pu",
    // en
    "price",
    "cost",
    "costs",
    "balance",
    "expense",
    "expenses",
    "income",
    "revenue",
    "salary",
    "rent",
    "subtotal",
    // es
    "precio",
    "coste",
    "costo",
    "saldo",
    "gasto",
    "gastos",
    "ingreso",
    "ingresos",
    "sueldo",
    "alquiler",
    // de
    "preis",
    "einzelpreis",
    "kosten",
    "summe",
    "gesamt",
    "netto",
    "brutto",
    "ausgaben",
    "einnahmen",
    "gehalt",
    "miete",
    // it
    "prezzo",
    "totale",
    "spesa",
    "spese",
    "entrate",
    "stipendio",
    "affitto",
    "imponibile",
    "lordo",
    // pt
    "preco",
    "custo",
    "despesa",
    "despesas",
    "receita",
    "receitas",
    "salario",
    "aluguel",
    // symboles
    "€",
    "$",
    "£",
    "eur",
    "euro",
    "euros",
    "usd",
];

pub(crate) const MOTS_TAXE: &[&str] = &["tva", "vat", "iva", "mwst", "ust", "tax", "taxe", "taxes"];

/// Intitulé d'un prix unitaire.
pub(crate) const MOTS_PRIX: &[&str] = &[
    "prix",
    "pu",
    "unitaire",
    "tarif",
    "price",
    "unit",
    "precio",
    "unitario",
    "preis",
    "einzelpreis",
    "stuckpreis",
    "prezzo",
    "preco",
];

/// Intitulé d'un total de ligne.
pub(crate) const MOTS_TOTAL: &[&str] = &[
    "total", "montant", "amount", "subtotal", "importe", "betrag", "gesamt", "summe", "importo",
    "totale", "valor",
];

pub(crate) fn est_ttc(m: &[String]) -> bool {
    contient(m, &["ttc", "gross", "brutto", "bruto", "lordo", "ivato"])
        || expression(m, &["incl", "vat"])
        || expression(m, &["including", "vat"])
        || expression(m, &["con", "iva"])
        || expression(m, &["com", "iva"])
        || expression(m, &["inkl", "mwst"])
        || expression(m, &["iva", "inclusa"])
        || expression(m, &["iva", "incluido"])
        || expression(m, &["iva", "incluida"])
}

pub(crate) fn est_ht(m: &[String]) -> bool {
    contient(m, &["ht", "net", "netto", "neto", "imponibile", "excl"])
        || expression(m, &["hors", "taxe"])
        || expression(m, &["hors", "taxes"])
        || expression(m, &["sin", "iva"])
        || expression(m, &["sem", "iva"])
        || expression(m, &["senza", "iva"])
        || expression(m, &["ohne", "mwst"])
        || expression(m, &["before", "tax"])
}

pub(crate) fn nature(m: &[String]) -> Option<Nature> {
    if m.is_empty() || m.len() > 6 {
        return None;
    }
    if contient(m, MOTS_MONTANT) {
        return Some(Nature::Monetaire);
    }
    if contient(m, MOTS_POURCENTAGE) {
        return Some(Nature::Pourcentage);
    }
    if contient(m, MOTS_DATE) {
        return Some(Nature::Date);
    }
    if contient(m, MOTS_ENTIER) {
        return Some(Nature::Entier);
    }
    if contient(m, MOTS_MONETAIRE) || est_ttc(m) || est_ht(m) {
        return Some(Nature::Monetaire);
    }
    if contient(m, MOTS_TAXE) {
        return Some(Nature::Taxe);
    }
    None
}

/// Rôle d'une colonne voisine dans le calcul d'une ligne.
#[derive(Clone, Debug)]
struct Voisine {
    col: u32,
    mots: Vec<String>,
    nature: Option<Nature>,
}

impl Voisine {
    fn quantite(&self) -> bool {
        self.nature == Some(Nature::Entier)
    }
    fn prix(&self) -> bool {
        contient(&self.mots, MOTS_PRIX) && !contient(&self.mots, MOTS_TOTAL)
    }
    fn ht(&self) -> bool {
        est_ht(&self.mots) && !est_ttc(&self.mots)
    }
    fn taxe(&self) -> bool {
        contient(&self.mots, MOTS_TAXE) && !self.ht() && !est_ttc(&self.mots)
    }
    fn taux(&self) -> bool {
        self.nature == Some(Nature::Pourcentage)
    }
}

impl Workbook {
    /// Que proposer pour l'intitulé qu'on vient de taper en `at` ? `None` si ce
    /// n'est pas un intitulé reconnu, ou s'il n'y a rien d'utile à proposer.
    pub fn colonne_qui_se_presente(&self, sheet: usize, at: CellRef) -> Option<ColonnePresentee> {
        let intitule = self.input(sheet, at).trim().to_string();
        if at.row + 1 >= MAX_ROWS
            || intitule.is_empty()
            || intitule.chars().count() > 40
            || is_formula(&intitule)
        {
            return None;
        }
        if !matches!(self.value(sheet, at), Value::Text(_)) {
            return None;
        }
        // Un nombre juste au-dessus : c'est une valeur de la liste, pas un intitulé.
        if at.row > 0
            && matches!(
                self.value(sheet, CellRef::new(at.row - 1, at.col)),
                Value::Number(_)
            )
        {
            return None;
        }
        let m = mots(&intitule);
        let nature = nature(&m)?;

        // Colonnes du tableau : intitulés contigus de part et d'autre.
        let texte = |col: u32| -> Option<String> {
            match self.value(sheet, CellRef::new(at.row, col)) {
                Value::Text(t) if !t.trim().is_empty() => Some(t),
                _ => None,
            }
        };
        let mut gauche = at.col;
        while gauche > 0 && at.col - gauche < MAX_LARGEUR && texte(gauche - 1).is_some() {
            gauche -= 1;
        }
        let mut droite = at.col;
        while droite + 1 < MAX_COLS && droite - at.col < MAX_LARGEUR && texte(droite + 1).is_some()
        {
            droite += 1;
        }
        let vide = |r: u32, c: u32| self.input(sheet, CellRef::new(r, c)).trim().is_empty();
        // Fin de la liste : dernière ligne avant une ligne entièrement vide.
        let mut fin = at.row;
        while fin - at.row < MAX_LIGNES
            && fin + 1 < MAX_ROWS
            && !(gauche..=droite).all(|c| vide(fin + 1, c))
        {
            fin += 1;
        }

        // La colonne sous l'intitulé : aucun texte, et ses nombres.
        let mut nombres = Vec::new();
        let mut deja_formatee = false;
        for r in at.row + 1..=fin {
            let cell = CellRef::new(r, at.col);
            match self.value(sheet, cell) {
                Value::Text(t) if !t.trim().is_empty() => return None,
                Value::Number(n) => nombres.push(n),
                _ => {}
            }
            if self.format(sheet, cell).number != NumberFormat::General {
                deja_formatee = true;
            }
        }

        let voisines: Vec<Voisine> = (gauche..=droite)
            .filter(|&c| c != at.col)
            .filter_map(|c| {
                let t = texte(c)?;
                let mots = mots(&t);
                let nature = self::nature(&mots);
                Some(Voisine {
                    col: c,
                    mots,
                    nature,
                })
            })
            .collect();

        // Le calcul de la ligne, si la colonne est vide.
        let calcul = if nombres.is_empty() && (at.row + 1..=fin).all(|r| vide(r, at.col)) {
            self.calcul_de_ligne(sheet, at, &m, nature, &voisines, fin)
        } else {
            None
        };

        // La nature retenue (une « TVA » seule se décide ici).
        let format = match nature {
            Nature::Monetaire => Some(FormatPresente::Monetaire),
            Nature::Date => Some(FormatPresente::Date),
            Nature::Entier => Some(FormatPresente::Entier),
            Nature::Pourcentage => Some(FormatPresente::Pourcentage),
            Nature::Taxe => {
                let montant = nombres.iter().any(|n| n.abs() > 1.0)
                    || matches!(calcul, Some((CalculPresente::TvaDepuisTaux { .. }, _, _)))
                    || (nombres.is_empty() && voisines.iter().any(|v| v.taux()));
                Some(if montant {
                    FormatPresente::Monetaire
                } else {
                    FormatPresente::Pourcentage
                })
            }
        };
        let format = format.filter(|f| match f {
            // 20 deviendrait 2 000 % ; une date sur de petits nombres n'a pas de sens.
            FormatPresente::Pourcentage => nombres.iter().all(|n| n.abs() <= 1.0),
            FormatPresente::Date => nombres.iter().all(|n| (1000.0..=200_000.0).contains(n)),
            _ => true,
        });
        let format = if deja_formatee {
            None
        } else {
            format.map(|f| {
                // Sous la liste, quelques lignes de plus pour les prochaines
                // saisies (jusqu'au premier texte).
                let mut bas = fin;
                while bas < fin + MARGE_PRESENTEE
                    && bas + 1 < MAX_ROWS
                    && !matches!(
                        self.value(sheet, CellRef::new(bas + 1, at.col)),
                        Value::Text(_)
                    )
                    && self.format(sheet, CellRef::new(bas + 1, at.col)).number
                        == NumberFormat::General
                {
                    bas += 1;
                }
                (
                    f,
                    Range::new(
                        CellRef::new(at.row + 1, at.col),
                        CellRef::new(bas.max(at.row + 1), at.col),
                    ),
                )
            })
        };
        if format.is_none() && calcul.is_none() {
            return None;
        }
        Some(ColonnePresentee {
            sheet,
            entete: at,
            intitule,
            format,
            calcul,
        })
    }

    /// La formule de la ligne qu'appellent l'intitulé et ses voisines, et les
    /// lignes où les deux sources sont des nombres.
    fn calcul_de_ligne(
        &self,
        sheet: usize,
        at: CellRef,
        m: &[String],
        nature: Nature,
        voisines: &[Voisine],
        fin: u32,
    ) -> Option<(CalculPresente, u32, u32)> {
        // La voisine la plus proche qui remplit un rôle.
        let proche = |role: &dyn Fn(&Voisine) -> bool| {
            voisines
                .iter()
                .filter(|v| role(v))
                .min_by_key(|v| v.col.abs_diff(at.col))
        };
        let est_taux = |v: &Voisine| -> Option<bool> {
            // Some(centiemes) si la colonne est un taux.
            let ns = self.nombres_de(sheet, v.col, at.row, fin);
            let fmt = self.format(sheet, CellRef::new(at.row + 1, v.col)).number;
            let en_pourcentage = matches!(fmt, NumberFormat::Percent(_));
            if ns.is_empty() {
                return None;
            }
            if en_pourcentage || ns.iter().all(|n| (0.0..=1.0).contains(n)) {
                Some(false)
            } else if v.taux() && ns.iter().all(|n| (0.0..=100.0).contains(n)) {
                Some(true)
            } else {
                None
            }
        };
        let ttc = est_ttc(m);
        let calcul = if ttc {
            let ht = voisines
                .iter()
                .filter(|v| v.ht() && !v.prix() && !v.taux())
                .min_by_key(|v| v.col.abs_diff(at.col))
                .or_else(|| proche(&|v| v.ht() && !v.taux()))?;
            let tva = proche(&|v| v.col != ht.col && (v.taxe() || v.taux()))?;
            match est_taux(tva) {
                Some(centiemes) => CalculPresente::TtcDepuisTaux {
                    ht: ht.col,
                    taux: tva.col,
                    centiemes,
                },
                None => CalculPresente::TtcDepuisMontant {
                    ht: ht.col,
                    tva: tva.col,
                },
            }
        } else if contient(m, MOTS_TAXE) && !est_ht(m) && nature != Nature::Pourcentage {
            // Montant de TVA : HT × taux.
            let ht = proche(&|v| v.ht() && !v.taux())?;
            let taux = proche(&|v| v.taux() && v.col != ht.col)?;
            let centiemes = est_taux(taux)?;
            CalculPresente::TvaDepuisTaux {
                ht: ht.col,
                taux: taux.col,
                centiemes,
            }
        } else if contient(m, MOTS_TOTAL) && nature == Nature::Monetaire {
            let quantite = proche(&|v| v.quantite())?;
            let prix = proche(&|v| v.prix() && v.col != quantite.col)?;
            CalculPresente::QuantiteFoisPrix {
                quantite: quantite.col,
                prix: prix.col,
            }
        } else {
            return None;
        };
        // Les lignes où les deux sources sont des nombres, depuis la première.
        let [a, b] = calcul.sources();
        let nombre =
            |r: u32, c: u32| matches!(self.value(sheet, CellRef::new(r, c)), Value::Number(_));
        let debut = at.row + 1;
        let mut der = None;
        let mut r = debut;
        while r <= fin && nombre(r, a) && nombre(r, b) {
            der = Some(r);
            r += 1;
        }
        der.map(|d| (calcul, debut, d))
    }

    /// Nombres d'une colonne entre l'intitulé (exclu) et `fin`.
    fn nombres_de(&self, sheet: usize, col: u32, entete: u32, fin: u32) -> Vec<f64> {
        (entete + 1..=fin)
            .filter_map(|r| match self.value(sheet, CellRef::new(r, col)) {
                Value::Number(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    /// Applique la proposition : le format (seulement sur les cellules encore
    /// au format Standard) et la formule de chaque ligne (seulement dans les
    /// cellules vides). Rend le nombre de cellules modifiées.
    pub fn presenter_colonne(&mut self, p: &ColonnePresentee) -> usize {
        let sheet = p.sheet;
        if sheet >= self.sheets.len() {
            return 0;
        }
        let mut n = 0;
        if let Some((calcul, debut, der)) = p.calcul {
            for r in debut..=der {
                let at = CellRef::new(r, p.entete.col);
                if self.input(sheet, at).trim().is_empty() {
                    self.set_input(sheet, at, &calcul.formule(r));
                    n += 1;
                }
            }
        }
        if let Some((f, zone)) = p.format {
            let mut nf = f.number_format();
            if f == FormatPresente::Pourcentage {
                // 5,5 % garde sa décimale.
                let decimale = (zone.start.row..=zone.end.row).any(|r| {
                    matches!(self.value(sheet, CellRef::new(r, zone.start.col)),
                        Value::Number(x) if ((x * 100.0) - (x * 100.0).round()).abs() > 1e-9)
                });
                if decimale {
                    nf = NumberFormat::Percent(1);
                }
            }
            for r in zone.start.row..=zone.end.row {
                let at = CellRef::new(r, zone.start.col);
                let mut fmt: CellFormat = self.format(sheet, at);
                if fmt.number == NumberFormat::General {
                    fmt.number = nf;
                    self.set_format(sheet, at, fmt);
                    n += 1;
                }
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> CellRef {
        CellRef::parse(s).unwrap()
    }

    fn wb(cells: &[(&str, &str)]) -> Workbook {
        let mut w = Workbook::new();
        for (a, v) in cells {
            w.set_input(0, c(a), v);
        }
        w
    }

    #[test]
    fn intitules_reconnus_dans_les_six_langues() {
        let cas = [
            ("Montant TTC", Some(Nature::Monetaire)),
            ("Prix unitaire", Some(Nature::Monetaire)),
            ("Date d'échéance", Some(Nature::Date)),
            ("Quantité", Some(Nature::Entier)),
            ("Qté", Some(Nature::Entier)),
            ("Taux de TVA", Some(Nature::Pourcentage)),
            ("Remise %", Some(Nature::Pourcentage)),
            ("Montant de la remise", Some(Nature::Monetaire)),
            ("TVA", Some(Nature::Taxe)),
            ("Amount", Some(Nature::Monetaire)),
            ("Due date", Some(Nature::Date)),
            ("Qty", Some(Nature::Entier)),
            ("VAT rate", Some(Nature::Pourcentage)),
            ("Importe", Some(Nature::Monetaire)),
            ("Fecha", Some(Nature::Date)),
            ("Cantidad", Some(Nature::Entier)),
            ("Betrag", Some(Nature::Monetaire)),
            ("Fälligkeit", Some(Nature::Date)),
            ("MwSt-Satz", Some(Nature::Pourcentage)),
            ("Prezzo", Some(Nature::Monetaire)),
            ("Quantità", Some(Nature::Entier)),
            ("Preço", Some(Nature::Monetaire)),
            ("Data", Some(Nature::Date)),
            ("Total (€)", Some(Nature::Monetaire)),
            ("Taux horaire", Some(Nature::Monetaire)),
            ("Nom du client", None),
            ("Désignation", None),
            ("Une phrase beaucoup trop longue pour un intitulé", None),
        ];
        for (texte, attendu) in cas {
            assert_eq!(nature(&mots(texte)), attendu, "{texte}");
        }
    }

    #[test]
    fn date_sur_colonne_vide_avec_marge() {
        let w = wb(&[
            ("A1", "Client"),
            ("A2", "Marc"),
            ("A3", "Léa"),
            ("B1", "Date"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("B1")).unwrap();
        let (f, zone) = p.format.unwrap();
        assert_eq!(f, FormatPresente::Date);
        assert_eq!(zone.start, c("B2"));
        assert_eq!(zone.end, CellRef::new(2 + MARGE_PRESENTEE, 1));
        assert!(p.calcul.is_none());
    }

    #[test]
    fn total_de_ligne_quantite_fois_prix() {
        let mut w = wb(&[
            ("A1", "Article"),
            ("B1", "Qté"),
            ("C1", "Prix unitaire"),
            ("A2", "Stylo"),
            ("B2", "3"),
            ("C2", "1,5"),
            ("A3", "Cahier"),
            ("B3", "2"),
            ("C3", "4"),
            ("D1", "Total"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("D1")).unwrap();
        assert_eq!(p.premiere_formule().as_deref(), Some("=B2*C2"));
        assert_eq!(p.lignes_calcul(), 2);
        assert_eq!(p.format.unwrap().0, FormatPresente::Monetaire);
        assert!(w.presenter_colonne(&p) > 2);
        assert_eq!(w.input(0, c("D3")), "=B3*C3");
        assert_eq!(w.value(0, c("D2")), Value::Number(4.5));
        assert_eq!(w.format(0, c("D2")).number, NumberFormat::Currency(2));
        assert_eq!(w.format(0, c("D10")).number, NumberFormat::Currency(2));
    }

    #[test]
    fn ttc_depuis_ht_et_taux() {
        let w = wb(&[
            ("A1", "Montant HT"),
            ("B1", "TVA"),
            ("A2", "100"),
            ("B2", "20 %"),
            ("A3", "50"),
            ("B3", "5,5 %"),
            ("C1", "Montant TTC"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("C1")).unwrap();
        assert_eq!(p.premiere_formule().as_deref(), Some("=A2*(1+B2)"));
        let mut w = w;
        w.presenter_colonne(&p);
        assert_eq!(w.value(0, c("C3")), Value::Number(52.75));
    }

    #[test]
    fn ttc_depuis_taux_tape_en_centiemes() {
        let w = wb(&[
            ("A1", "HT"),
            ("B1", "Taux TVA"),
            ("A2", "100"),
            ("B2", "20"),
            ("C1", "TTC"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("C1")).unwrap();
        assert_eq!(p.premiere_formule().as_deref(), Some("=A2*(1+B2/100)"));
    }

    #[test]
    fn ttc_depuis_ht_et_montant_de_tva() {
        let w = wb(&[
            ("A1", "Total HT"),
            ("B1", "TVA"),
            ("A2", "100"),
            ("B2", "20"),
            ("A3", "200"),
            ("B3", "40"),
            ("C1", "Total TTC"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("C1")).unwrap();
        assert_eq!(p.premiere_formule().as_deref(), Some("=A2+B2"));
        assert_eq!(p.lignes_calcul(), 2);
    }

    #[test]
    fn montant_de_tva_depuis_un_taux() {
        let w = wb(&[
            ("A1", "Prix HT"),
            ("B1", "Taux"),
            ("A2", "100"),
            ("B2", "20 %"),
            ("C1", "TVA"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("C1")).unwrap();
        assert_eq!(p.premiere_formule().as_deref(), Some("=A2*B2"));
        assert_eq!(p.format.unwrap().0, FormatPresente::Monetaire);
    }

    #[test]
    fn tva_seule_selon_les_valeurs() {
        let w = wb(&[("A1", "TVA"), ("A2", "0,2"), ("A3", "0,055")]);
        let p = w.colonne_qui_se_presente(0, c("A1")).unwrap();
        assert_eq!(p.format.unwrap().0, FormatPresente::Pourcentage);
        let mut w2 = w.clone();
        w2.presenter_colonne(&p);
        assert_eq!(w2.format(0, c("A2")).number, NumberFormat::Percent(1));
        let w = wb(&[("A1", "TVA"), ("A2", "20"), ("A3", "11")]);
        let p = w.colonne_qui_se_presente(0, c("A1")).unwrap();
        assert_eq!(p.format.unwrap().0, FormatPresente::Monetaire);
    }

    #[test]
    fn prudence() {
        // Une colonne de textes n'est pas une colonne de montants.
        let w = wb(&[("A1", "Prix"), ("A2", "gratuit")]);
        assert!(w.colonne_qui_se_presente(0, c("A1")).is_none());
        // Un format déjà choisi n'est pas remplacé (et rien d'autre à proposer).
        let mut w = wb(&[("A1", "Prix"), ("A2", "12")]);
        let mut f = w.format(0, c("A2"));
        f.number = NumberFormat::Number(2);
        w.set_format(0, c("A2"), f);
        assert!(w.colonne_qui_se_presente(0, c("A1")).is_none());
        // Un taux tapé en « 20 » ne devient pas 2 000 %.
        let w = wb(&[("A1", "Taux"), ("A2", "20")]);
        assert!(w.colonne_qui_se_presente(0, c("A1")).is_none());
        // Un intitulé inconnu, une formule, un nombre : rien.
        let w = wb(&[("A1", "Désignation"), ("B1", "=1+1"), ("C1", "12")]);
        for a in ["A1", "B1", "C1", "D1"] {
            assert!(w.colonne_qui_se_presente(0, c(a)).is_none(), "{a}");
        }
        // Un texte sous un nombre est une valeur de la liste, pas un intitulé.
        let w = wb(&[("A1", "12"), ("A2", "Total")]);
        assert!(w.colonne_qui_se_presente(0, c("A2")).is_none());
        // La colonne contient déjà des valeurs : le format seulement, pas de formule.
        let w = wb(&[
            ("A1", "Qté"),
            ("B1", "Prix"),
            ("C1", "Total"),
            ("A2", "2"),
            ("B2", "3"),
            ("C2", "7"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("C1")).unwrap();
        assert!(p.calcul.is_none());
        assert!(p.format.is_some());
    }

    #[test]
    fn la_formule_ne_deborde_pas_sur_le_total() {
        let w = wb(&[
            ("A1", "Quantité"),
            ("B1", "Prix"),
            ("A2", "1"),
            ("B2", "10"),
            ("A3", "2"),
            ("B3", "20"),
            ("A4", "Total"),
            ("B4", "=SOMME(B2:B3)"),
            ("C1", "Montant"),
        ]);
        let p = w.colonne_qui_se_presente(0, c("C1")).unwrap();
        assert_eq!(p.calcul.map(|(_, a, b)| (a, b)), Some((1, 2)));
    }

    #[test]
    fn hors_feuille_ne_panique_pas() {
        let mut w = Workbook::new();
        assert!(w.colonne_qui_se_presente(5, c("A1")).is_none());
        let p = ColonnePresentee {
            sheet: 9,
            entete: c("A1"),
            intitule: "Prix".into(),
            format: Some((FormatPresente::Monetaire, Range::new(c("A2"), c("A3")))),
            calcul: None,
        };
        assert_eq!(w.presenter_colonne(&p), 0);
        // Intitulé tout au bout de la feuille.
        let mut w = Workbook::new();
        let fin = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
        w.set_input(0, fin, "Prix");
        let _ = w.colonne_qui_se_presente(0, fin);
    }
}
