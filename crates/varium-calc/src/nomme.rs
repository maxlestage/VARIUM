//! « Le total qui se nomme » : sous une ligne de total, Varium propose d'un
//! clic les petites lignes qui la suivent presque toujours :
//! - **TVA** et **Total TTC** sous un total hors taxe (colonne « Montant HT »,
//!   « Net », « Netto », « Imponibile »… ou ligne « Total HT »), quand le
//!   tableau n'a pas déjà sa colonne de TVA ou de TTC. Le taux est écrit dans
//!   sa propre cellule (20 % en France, 19 % en Allemagne, 21 % en Espagne,
//!   22 % en Italie, 23 % au Portugal), pour qu'on le change d'un geste ;
//! - **Reste à payer** quand une colonne « Payé », « Acompte », « Réglé »…
//!   a son total à côté d'un montant ;
//! - **Écart** quand une colonne « Prévu » (« Budget ») et une colonne
//!   « Réel » (« Réalisé ») ont chacune leur total.
//!
//! Les mots écrits dans les cellules suivent la langue du tableau (devinée
//! d'après ses intitulés, sinon celle de l'interface).
//!
//! Règles prudentes : la ligne de total compte des plages de la liste
//! (`SOMME(E2:E9)`), une colonne au moins est libre pour les intitulés, et
//! les lignes du dessous sont entièrement vides sur toute la largeur du
//! tableau (sinon c'est que l'utilisateur les a déjà écrites lui-même).

use crate::complete::{MOTS_LIGNE_TOTAL, plage_verticale};
use crate::eval::is_formula;
use crate::format::NumberFormat;
use crate::presente::{MOTS_TAXE, Nature, contient, est_ht, est_ttc, mots, nature};
use crate::refs::{CellRef, MAX_COLS, MAX_ROWS};
use crate::value::Value;
use crate::workbook::Workbook;

/// Longueur maximale d'une liste examinée.
const MAX_LIGNES: u32 = 10_000;

/// Largeur maximale de l'en-tête d'un tableau examiné.
const MAX_LARGEUR: u32 = 64;

/// Sorte de ligne proposée sous le total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GenreSuite {
    /// Montant de la TVA sur le total hors taxe.
    Tva,
    /// Total toutes taxes comprises.
    Ttc,
    /// Montant dû moins ce qui est déjà payé.
    ResteAPayer,
    /// Réel moins prévu.
    Ecart,
}

/// Une ligne proposée sous le total.
#[derive(Clone, Debug, PartialEq)]
pub struct LigneSuite {
    pub genre: GenreSuite,
    /// Ligne de la feuille.
    pub row: u32,
    /// Colonne de la formule.
    pub col: u32,
    /// Formule écrite (`=E10*D11`).
    pub formule: String,
    /// Mot écrit dans la colonne des intitulés (« TVA », « Reste à payer »…).
    pub intitule: String,
    /// Cellule du taux et sa valeur (TVA seulement).
    pub taux: Option<(u32, f64)>,
}

/// Ce que Varium propose sous une ligne de total.
#[derive(Clone, Debug, PartialEq)]
pub struct SuiteDuTotal {
    pub sheet: usize,
    /// Ligne des intitulés du tableau.
    pub entete: u32,
    /// Ligne du total.
    pub ligne_total: u32,
    /// Colonne des intitulés (« Total », « TVA »…).
    pub etiquette: u32,
    /// Colonnes du tableau.
    pub gauche: u32,
    pub droite: u32,
    /// Lignes proposées, de haut en bas.
    pub lignes: Vec<LigneSuite>,
}

impl SuiteDuTotal {
    /// Les sortes de lignes proposées, dans l'ordre.
    pub fn genres(&self) -> Vec<GenreSuite> {
        self.lignes.iter().map(|l| l.genre).collect()
    }
}

/// Langue d'un tableau, pour les mots écrits dans les cellules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Langue {
    Fr,
    En,
    Es,
    De,
    It,
    Pt,
}

impl Langue {
    fn depuis_code(code: &str) -> Langue {
        match code.get(..2).unwrap_or("") {
            "en" => Langue::En,
            "es" => Langue::Es,
            "de" => Langue::De,
            "it" => Langue::It,
            "pt" => Langue::Pt,
            _ => Langue::Fr,
        }
    }

    /// Taux normal de TVA du pays principal de la langue.
    fn taux_tva(self) -> f64 {
        match self {
            Langue::Fr | Langue::En => 0.20,
            Langue::Es => 0.21,
            Langue::De => 0.19,
            Langue::It => 0.22,
            Langue::Pt => 0.23,
        }
    }

    fn intitule(self, genre: GenreSuite) -> &'static str {
        use GenreSuite as G;
        use Langue as L;
        match (genre, self) {
            (G::Tva, L::Fr) => "TVA",
            (G::Tva, L::En) => "VAT",
            (G::Tva, L::De) => "MwSt.",
            (G::Tva, L::Es | L::It | L::Pt) => "IVA",
            (G::Ttc, L::Fr) => "Total TTC",
            (G::Ttc, L::En) => "Total incl. VAT",
            (G::Ttc, L::Es) => "Total con IVA",
            (G::Ttc, L::De) => "Gesamt brutto",
            (G::Ttc, L::It) => "Totale IVA inclusa",
            (G::Ttc, L::Pt) => "Total com IVA",
            (G::ResteAPayer, L::Fr) => "Reste à payer",
            (G::ResteAPayer, L::En) => "Balance due",
            (G::ResteAPayer, L::Es) => "Pendiente de pago",
            (G::ResteAPayer, L::De) => "Restbetrag",
            (G::ResteAPayer, L::It) => "Da pagare",
            (G::ResteAPayer, L::Pt) => "Falta pagar",
            (G::Ecart, L::Fr) => "Écart",
            (G::Ecart, L::En) => "Variance",
            (G::Ecart, L::Es) => "Diferencia",
            (G::Ecart, L::De) => "Abweichung",
            (G::Ecart, L::It) => "Scostamento",
            (G::Ecart, L::Pt) => "Diferença",
        }
    }
}

/// Mots qui trahissent la langue d'un intitulé (sans accents, en minuscules).
const MOTS_LANGUE: &[(&str, Langue)] = &[
    ("ht", Langue::Fr),
    ("hors", Langue::Fr),
    ("montant", Langue::Fr),
    ("tva", Langue::Fr),
    ("paye", Langue::Fr),
    ("payee", Langue::Fr),
    ("regle", Langue::Fr),
    ("acompte", Langue::Fr),
    ("prevu", Langue::Fr),
    ("reel", Langue::Fr),
    ("realise", Langue::Fr),
    ("designation", Langue::Fr),
    ("quantite", Langue::Fr),
    ("prix", Langue::Fr),
    ("net", Langue::En),
    ("excl", Langue::En),
    ("amount", Langue::En),
    ("paid", Langue::En),
    ("deposit", Langue::En),
    ("planned", Langue::En),
    ("actual", Langue::En),
    ("price", Langue::En),
    ("quantity", Langue::En),
    ("vat", Langue::En),
    ("neto", Langue::Es),
    ("sin", Langue::Es),
    ("importe", Langue::Es),
    ("pagado", Langue::Es),
    ("anticipo", Langue::Es),
    ("presupuesto", Langue::Es),
    ("realizado", Langue::Es),
    ("precio", Langue::Es),
    ("cantidad", Langue::Es),
    ("netto", Langue::De),
    ("ohne", Langue::De),
    ("betrag", Langue::De),
    ("bezahlt", Langue::De),
    ("anzahlung", Langue::De),
    ("geplant", Langue::De),
    ("ist", Langue::De),
    ("preis", Langue::De),
    ("menge", Langue::De),
    ("mwst", Langue::De),
    ("imponibile", Langue::It),
    ("senza", Langue::It),
    ("importo", Langue::It),
    ("pagato", Langue::It),
    ("acconto", Langue::It),
    ("preventivo", Langue::It),
    ("effettivo", Langue::It),
    ("prezzo", Langue::It),
    ("quantita", Langue::It),
    ("sem", Langue::Pt),
    ("valor", Langue::Pt),
    ("pago", Langue::Pt),
    ("adiantamento", Langue::Pt),
    ("orcamento", Langue::Pt),
    ("preco", Langue::Pt),
    ("quantidade", Langue::Pt),
];

/// Colonne de ce qui est déjà payé.
const MOTS_PAYE: &[&str] = &[
    "paye",
    "payee",
    "payes",
    "regle",
    "reglee",
    "regles",
    "acompte",
    "acomptes",
    "verse",
    "encaisse",
    "paid",
    "deposit",
    "received",
    "pagado",
    "anticipo",
    "abonado",
    "cobrado",
    "bezahlt",
    "gezahlt",
    "anzahlung",
    "pagato",
    "acconto",
    "versato",
    "incassato",
    "pago",
    "adiantamento",
    "sinal",
    "recebido",
];

/// Colonne du prévu.
const MOTS_PREVU: &[&str] = &[
    "prevu",
    "prevus",
    "prevision",
    "previsionnel",
    "budget",
    "objectif",
    "planned",
    "forecast",
    "target",
    "previsto",
    "presupuesto",
    "presupuestado",
    "geplant",
    "plan",
    "soll",
    "preventivo",
    "obiettivo",
    "orcamento",
    "orcado",
    "meta",
];

/// Colonne du réel.
const MOTS_REEL: &[&str] = &[
    "reel",
    "reels",
    "realise",
    "realises",
    "constate",
    "actual",
    "actuals",
    "spent",
    "real",
    "realizado",
    "gastado",
    "ist",
    "tatsachlich",
    "effettivo",
    "reale",
    "consuntivo",
    "speso",
    "gasto",
];

/// Une colonne totalisée dans la ligne de total.
struct Totalisee {
    col: u32,
    mots: Vec<String>,
}

impl Workbook {
    /// Que proposer sous la ligne de total du tableau qui contient `at` (une
    /// cellule de la liste, de son en-tête ou de sa ligne de total) ?
    /// `langue` : code de la langue de l'interface (« fr », « en »…), pour
    /// les mots écrits quand les intitulés ne trahissent pas leur langue.
    pub fn suite_du_total(&self, sheet: usize, at: CellRef, langue: &str) -> Option<SuiteDuTotal> {
        self.sheets.get(sheet)?;
        if at.row >= MAX_ROWS || at.col >= MAX_COLS {
            return None;
        }
        let vide = |r: u32, c: u32| self.input(sheet, CellRef::new(r, c)).trim().is_empty();
        // L'en-tête et la ligne de total.
        let (entete, ligne_total) = match debut_de_plage(self.input(sheet, at), at.col) {
            // On est sur une formule de total : l'en-tête est juste au-dessus
            // de sa plage.
            Some(debut) if debut >= 1 && debut < at.row => (debut - 1, at.row),
            _ => {
                if vide(at.row, at.col) {
                    return None;
                }
                let mut entete = at.row;
                while entete > 0 && at.row - entete < MAX_LIGNES && !vide(entete - 1, at.col) {
                    entete -= 1;
                }
                (entete, 0)
            }
        };
        let texte = |col: u32| -> bool {
            let at = CellRef::new(entete, col);
            matches!(self.value(sheet, at), Value::Text(t) if !t.trim().is_empty())
                && !is_formula(self.input(sheet, at))
        };
        if !texte(at.col) {
            return None;
        }
        let mut gauche = at.col;
        while gauche > 0 && at.col - gauche < MAX_LARGEUR && texte(gauche - 1) {
            gauche -= 1;
        }
        let mut droite = at.col;
        while droite + 1 < MAX_COLS && droite - at.col < MAX_LARGEUR && texte(droite + 1) {
            droite += 1;
        }
        let ligne_total = if ligne_total > 0 {
            ligne_total
        } else {
            // Fin de la liste : la ligne de total est la dernière, ou vient
            // juste après une ligne vide.
            let mut fin = entete;
            while fin - entete < MAX_LIGNES
                && fin + 1 < MAX_ROWS
                && !(gauche..=droite).all(|c| vide(fin + 1, c))
            {
                fin += 1;
            }
            if fin > entete && self.est_ligne_de_total(sheet, fin, gauche, droite, entete) {
                fin
            } else if fin + 2 < MAX_ROWS
                && self.est_ligne_de_total(sheet, fin + 2, gauche, droite, entete)
            {
                fin + 2
            } else {
                return None;
            }
        };
        if ligne_total <= entete + 1 || ligne_total + 3 >= MAX_ROWS {
            return None;
        }

        // Les colonnes totalisées (sommes sur la liste, pas des moyennes).
        let mots_entete = |c: u32| mots(self.input(sheet, CellRef::new(entete, c)));
        let totalisees: Vec<Totalisee> = (gauche..=droite)
            .filter(|&c| {
                let f = self
                    .input(sheet, CellRef::new(ligne_total, c))
                    .to_uppercase();
                is_formula(&f)
                    && ["SOMME(", "SUM(", "SOUS.TOTAL(", "SUBTOTAL("]
                        .iter()
                        .any(|n| f.contains(n))
                    && plage_verticale(&f, entete)
            })
            .map(|col| Totalisee {
                col,
                mots: mots_entete(col),
            })
            .collect();
        if totalisees.is_empty() {
            return None;
        }

        // La colonne des intitulés : celle qui dit déjà « Total », sinon la
        // première du tableau si elle est libre.
        let mot_total = (gauche..=droite).find(|&c| {
            !is_formula(self.input(sheet, CellRef::new(ligne_total, c)))
                && matches!(self.value(sheet, CellRef::new(ligne_total, c)),
                    Value::Text(t) if contient(&mots(&t), MOTS_LIGNE_TOTAL))
        });
        let etiquette = match mot_total {
            Some(c) => c,
            None if vide(ligne_total, gauche) && !totalisees.iter().any(|t| t.col == gauche) => {
                gauche
            }
            None => return None,
        };
        let mots_ligne = mot_total
            .map(|c| mots(self.input(sheet, CellRef::new(ligne_total, c))))
            .unwrap_or_default();

        // La langue du tableau : celle de ses intitulés, sinon l'interface.
        let langue = {
            let mut tous: Vec<String> = (gauche..=droite).flat_map(mots_entete).collect();
            tous.extend(mots_ligne.iter().cloned());
            tous.iter()
                .find_map(|w| MOTS_LANGUE.iter().find(|(m, _)| m == w).map(|&(_, l)| l))
                .unwrap_or_else(|| Langue::depuis_code(langue))
        };

        let cellule = |r: u32, c: u32| CellRef::new(r, c).to_string();
        let mut lignes = Vec::new();
        let mut prochaine = ligne_total + 1;
        // Le montant dû : la colonne et la ligne qui le portent.
        let mut du: Option<(u32, u32)> = None;

        // TVA et TTC sous un total hors taxe.
        let deja_taxe = (gauche..=droite).any(|c| {
            let m = mots_entete(c);
            est_ttc(&m) || (contient(&m, MOTS_TAXE) && !est_ht(&m))
        });
        let monetaires: Vec<&Totalisee> = totalisees
            .iter()
            .filter(|t| {
                nature(&t.mots) == Some(Nature::Monetaire)
                    || matches!(
                        self.format(sheet, CellRef::new(ligne_total, t.col)).number,
                        NumberFormat::Currency(_)
                    )
            })
            .collect();
        let ht = totalisees
            .iter()
            .find(|t| est_ht(&t.mots) && !est_ttc(&t.mots))
            .or_else(|| {
                (est_ht(&mots_ligne) && !est_ttc(&mots_ligne) && monetaires.len() == 1)
                    .then(|| monetaires[0])
            });
        if let Some(ht) = ht.filter(|_| !deja_taxe) {
            let taux = langue.taux_tva();
            // Le taux dans sa propre cellule, juste à gauche du montant, si
            // elle est dans le tableau et pas dans la colonne des intitulés.
            let col_taux = (ht.col > gauche && ht.col - 1 != etiquette).then(|| ht.col - 1);
            let total = cellule(ligne_total, ht.col);
            let formule = match col_taux {
                Some(c) => format!("={total}*{}", cellule(prochaine, c)),
                None => format!("={total}*{}%", (taux * 100.0).round()),
            };
            lignes.push(LigneSuite {
                genre: GenreSuite::Tva,
                row: prochaine,
                col: ht.col,
                formule,
                intitule: langue.intitule(GenreSuite::Tva).to_string(),
                taux: col_taux.map(|c| (c, taux)),
            });
            lignes.push(LigneSuite {
                genre: GenreSuite::Ttc,
                row: prochaine + 1,
                col: ht.col,
                formule: format!("={total}+{}", cellule(prochaine, ht.col)),
                intitule: langue.intitule(GenreSuite::Ttc).to_string(),
                taux: None,
            });
            du = Some((ht.col, prochaine + 1));
            prochaine += 2;
        }

        // Reste à payer.
        let paye = totalisees
            .iter()
            .find(|t| contient(&t.mots, MOTS_PAYE) && !contient(&t.mots, MOTS_PREVU));
        if let Some(paye) = paye {
            let montant = du.or_else(|| {
                let autres: Vec<&&Totalisee> =
                    monetaires.iter().filter(|t| t.col != paye.col).collect();
                autres
                    .iter()
                    .find(|t| est_ttc(&t.mots))
                    .or(autres.last())
                    .map(|t| (t.col, ligne_total))
            });
            if let Some((col, row)) = montant {
                lignes.push(LigneSuite {
                    genre: GenreSuite::ResteAPayer,
                    row: prochaine,
                    col,
                    formule: format!("={}-{}", cellule(row, col), cellule(ligne_total, paye.col)),
                    intitule: langue.intitule(GenreSuite::ResteAPayer).to_string(),
                    taux: None,
                });
                prochaine += 1;
            }
        }

        // Écart entre le réel et le prévu.
        let prevu = totalisees.iter().find(|t| contient(&t.mots, MOTS_PREVU));
        let reel = totalisees
            .iter()
            .find(|t| contient(&t.mots, MOTS_REEL) && !contient(&t.mots, MOTS_PREVU));
        if let (Some(prevu), Some(reel)) = (prevu, reel)
            && prevu.col != reel.col
        {
            lignes.push(LigneSuite {
                genre: GenreSuite::Ecart,
                row: prochaine,
                col: reel.col,
                formule: format!(
                    "={}-{}",
                    cellule(ligne_total, reel.col),
                    cellule(ligne_total, prevu.col)
                ),
                intitule: langue.intitule(GenreSuite::Ecart).to_string(),
                taux: None,
            });
            prochaine += 1;
        }

        if lignes.is_empty() || prochaine >= MAX_ROWS {
            return None;
        }
        // Les lignes du dessous doivent être libres sur toute la largeur du
        // tableau : sinon l'utilisateur les a déjà écrites.
        if (ligne_total + 1..prochaine).any(|r| (gauche..=droite).any(|c| !vide(r, c))) {
            return None;
        }
        Some(SuiteDuTotal {
            sheet,
            entete,
            ligne_total,
            etiquette,
            gauche,
            droite,
            lignes,
        })
    }

    /// Écrit les lignes proposées sous le total : intitulés, taux, formules au
    /// format du total (en gras pour le TTC et le reste à payer), seulement
    /// dans des cellules vides. Rend le nombre de cellules écrites.
    pub fn nommer_la_suite(&mut self, p: &SuiteDuTotal) -> usize {
        let sheet = p.sheet;
        if sheet >= self.sheets.len() || p.ligne_total >= MAX_ROWS || p.etiquette >= MAX_COLS {
            return 0;
        }
        let libre = |w: &Workbook, at: CellRef| w.input(sheet, at).trim().is_empty();
        let mut n = 0;
        for l in &p.lignes {
            if l.row >= MAX_ROWS || l.col >= MAX_COLS {
                continue;
            }
            let at = CellRef::new(l.row, l.col);
            if !libre(self, at) {
                continue;
            }
            let gras = matches!(l.genre, GenreSuite::Ttc | GenreSuite::ResteAPayer);
            let modele = self.format(sheet, CellRef::new(p.ligne_total, l.col));
            if let Some((c, taux)) = l.taux
                && c < MAX_COLS
            {
                let t = CellRef::new(l.row, c);
                if libre(self, t) {
                    self.set_input(sheet, t, &format!("{taux}").replace('.', ","));
                    let mut f = self.format(sheet, t);
                    f.number = NumberFormat::Percent(0);
                    self.set_format(sheet, t, f);
                    n += 1;
                }
            }
            self.set_input(sheet, at, &l.formule);
            let mut f = self.format(sheet, at);
            f.number = modele.number;
            f.bold = gras;
            self.set_format(sheet, at, f);
            n += 1;
            let e = CellRef::new(l.row, p.etiquette);
            if libre(self, e) {
                self.set_input(sheet, e, &l.intitule);
                let mut f = self.format(sheet, e);
                f.bold = gras;
                self.set_format(sheet, e, f);
                n += 1;
            }
        }
        n
    }
}

/// Ligne de début de la plage d'une formule de total sur la colonne `col`
/// (`=SOMME(E2:E9)` → 1), si la formule en est une.
fn debut_de_plage(input: &str, col: u32) -> Option<u32> {
    if !is_formula(input) {
        return None;
    }
    let f = input.to_uppercase();
    if !["SOMME(", "SUM(", "SOUS.TOTAL(", "SUBTOTAL("]
        .iter()
        .any(|n| f.contains(n))
    {
        return None;
    }
    f.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == ':' || ch == '$' || ch == '!'))
        .filter_map(|t| {
            let t = t.rsplit('!').next().unwrap_or(t).replace('$', "");
            let (a, b) = t.split_once(':')?;
            let (a, b) = (CellRef::parse(a)?, CellRef::parse(b)?);
            (a.col == col && b.col == col && a.row < b.row).then_some(a.row)
        })
        .next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::CellFormat;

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

    /// Un devis hors taxe : désignation, quantité, prix unitaire, montant HT.
    fn devis() -> Workbook {
        let mut w = wb(&[
            ("A1", "Désignation"),
            ("B1", "Quantité"),
            ("C1", "Prix unitaire"),
            ("D1", "Montant HT"),
            ("A2", "Pose"),
            ("B2", "2"),
            ("C2", "50"),
            ("D2", "=B2*C2"),
            ("A3", "Peinture"),
            ("B3", "3"),
            ("C3", "20"),
            ("D3", "=B3*C3"),
            ("A4", "Nettoyage"),
            ("B4", "1"),
            ("C4", "40"),
            ("D4", "=B4*C4"),
            ("A5", "Total"),
            ("B5", "=SOMME(B2:B4)"),
            ("D5", "=SOMME(D2:D4)"),
        ]);
        w.set_format(
            0,
            c("D5"),
            CellFormat {
                number: NumberFormat::Currency(2),
                bold: true,
                ..CellFormat::default()
            },
        );
        w
    }

    #[test]
    fn tva_et_ttc_sous_un_total_hors_taxe() {
        let mut w = devis();
        // Depuis le total, depuis la liste ou depuis l'en-tête : même réponse.
        let p = w.suite_du_total(0, c("D5"), "fr").unwrap();
        assert_eq!(w.suite_du_total(0, c("B3"), "fr"), Some(p.clone()));
        assert_eq!(w.suite_du_total(0, c("A1"), "fr"), Some(p.clone()));
        assert_eq!((p.entete, p.ligne_total, p.etiquette), (0, 4, 0));
        assert_eq!(p.genres(), vec![GenreSuite::Tva, GenreSuite::Ttc]);
        assert_eq!(p.lignes[0].formule, "=D5*C6");
        assert_eq!(p.lignes[0].taux, Some((2, 0.2)));
        assert_eq!(p.lignes[1].formule, "=D5+D6");
        let n = w.nommer_la_suite(&p);
        assert_eq!(n, 5);
        assert_eq!(w.input(0, c("A6")), "TVA");
        assert_eq!(w.input(0, c("A7")), "Total TTC");
        assert_eq!(w.value(0, c("C6")), Value::Number(0.2));
        assert_eq!(w.format(0, c("C6")).number, NumberFormat::Percent(0));
        assert_eq!(w.value(0, c("D5")), Value::Number(200.0));
        assert_eq!(w.value(0, c("D6")), Value::Number(40.0));
        assert_eq!(w.value(0, c("D7")), Value::Number(240.0));
        assert_eq!(w.format(0, c("D7")).number, NumberFormat::Currency(2));
        assert!(w.format(0, c("D7")).bold && w.format(0, c("A7")).bold);
        assert!(!w.format(0, c("D6")).bold);
        // Changer le taux suffit.
        w.set_input(0, c("C6"), "0,055");
        assert_eq!(w.value(0, c("D7")), Value::Number(211.0));
        // Une fois écrites, plus rien à proposer.
        assert_eq!(w.suite_du_total(0, c("D5"), "fr"), None);
    }

    #[test]
    fn taux_dans_la_formule_sans_colonne_libre() {
        // Deux colonnes : l'intitulé, puis le montant HT.
        let mut w = wb(&[
            ("A1", "Poste"),
            ("B1", "HT"),
            ("A2", "Loyer"),
            ("B2", "800"),
            ("A3", "Électricité"),
            ("B3", "60"),
            ("A4", "Total"),
            ("B4", "=SOMME(B2:B3)"),
        ]);
        let p = w.suite_du_total(0, c("B4"), "fr").unwrap();
        assert_eq!(p.lignes[0].formule, "=B4*20%");
        assert_eq!(p.lignes[0].taux, None);
        w.nommer_la_suite(&p);
        assert_eq!(w.value(0, c("B5")), Value::Number(172.0));
        assert_eq!(w.value(0, c("B6")), Value::Number(1032.0));
    }

    #[test]
    fn total_ht_reconnu_a_son_intitule_de_ligne() {
        // La colonne s'appelle « Montant », la ligne « Total HT ».
        let w = wb(&[
            ("A1", "Article"),
            ("B1", "Montant"),
            ("A2", "a"),
            ("B2", "10"),
            ("A3", "b"),
            ("B3", "20"),
            ("A4", "Total HT"),
            ("B4", "=SOMME(B2:B3)"),
        ]);
        let p = w.suite_du_total(0, c("A2"), "fr").unwrap();
        assert_eq!(p.genres(), vec![GenreSuite::Tva, GenreSuite::Ttc]);
        // Sans « HT » nulle part : pas de TVA inventée.
        let mut w2 = w.clone();
        w2.set_input(0, c("A4"), "Total");
        assert_eq!(w2.suite_du_total(0, c("A2"), "fr"), None);
    }

    #[test]
    fn rien_quand_le_tableau_a_deja_sa_tva_ou_ses_lignes() {
        // Une colonne de TVA : le TTC se calcule ligne par ligne.
        let mut w = devis();
        w.set_input(0, c("E1"), "TVA");
        for r in 2..=4 {
            w.set_input(0, c(&format!("E{r}")), &format!("=D{r}*0,2"));
        }
        w.set_input(0, c("E5"), "=SOMME(E2:E4)");
        assert_eq!(w.suite_du_total(0, c("D5"), "fr"), None);
        // Quelque chose écrit sous le total : on ne touche à rien.
        let mut w = devis();
        w.set_input(0, c("C7"), "note");
        assert_eq!(w.suite_du_total(0, c("D5"), "fr"), None);
        // Pas de ligne de total.
        let mut w = devis();
        for a in ["A5", "B5", "D5"] {
            w.set_input(0, c(a), "");
        }
        assert_eq!(w.suite_du_total(0, c("B3"), "fr"), None);
    }

    #[test]
    fn reste_a_payer() {
        let mut w = wb(&[
            ("A1", "Client"),
            ("B1", "Montant"),
            ("C1", "Acompte"),
            ("A2", "Marc"),
            ("B2", "500"),
            ("C2", "100"),
            ("A3", "Léa"),
            ("B3", "300"),
            ("C3", "300"),
            ("A4", "Paul"),
            ("B4", "200"),
            ("C4", "0"),
            ("A5", "Total"),
            ("B5", "=SOMME(B2:B4)"),
            ("C5", "=SOMME(C2:C4)"),
        ]);
        let p = w.suite_du_total(0, c("C5"), "fr").unwrap();
        assert_eq!(p.genres(), vec![GenreSuite::ResteAPayer]);
        assert_eq!(p.lignes[0].formule, "=B5-C5");
        w.nommer_la_suite(&p);
        assert_eq!(w.input(0, c("A6")), "Reste à payer");
        assert_eq!(w.value(0, c("B6")), Value::Number(600.0));
    }

    #[test]
    fn ttc_puis_reste_a_payer() {
        // Un total HT, un acompte : TVA, TTC, puis le reste sur le TTC.
        let w = wb(&[
            ("A1", "Prestation"),
            ("B1", "Montant HT"),
            ("C1", "Acompte"),
            ("A2", "a"),
            ("B2", "100"),
            ("C2", "20"),
            ("A3", "b"),
            ("B3", "100"),
            ("C3", "0"),
            ("A4", "Total"),
            ("B4", "=SOMME(B2:B3)"),
            ("C4", "=SOMME(C2:C3)"),
        ]);
        let p = w.suite_du_total(0, c("B4"), "fr").unwrap();
        assert_eq!(
            p.genres(),
            vec![GenreSuite::Tva, GenreSuite::Ttc, GenreSuite::ResteAPayer]
        );
        // Le taux ne va pas dans la colonne des intitulés : formule avec 20 %.
        assert_eq!(p.lignes[0].formule, "=B4*20%");
        assert_eq!(p.lignes[2].formule, "=B6-C4");
        let mut w = w;
        w.nommer_la_suite(&p);
        assert_eq!(w.value(0, c("B7")), Value::Number(220.0));
    }

    #[test]
    fn ecart_au_budget_entre_deux_lignes_vides() {
        // Total séparé de la liste par une ligne vide.
        let mut w = wb(&[
            ("A1", "Poste"),
            ("B1", "Prévu"),
            ("C1", "Réel"),
            ("A2", "Courses"),
            ("B2", "400"),
            ("C2", "430"),
            ("A3", "Loisirs"),
            ("B3", "100"),
            ("C3", "80"),
            ("A5", "Total"),
            ("B5", "=SOMME(B2:B3)"),
            ("C5", "=SOMME(C2:C3)"),
        ]);
        let p = w.suite_du_total(0, c("B2"), "fr").unwrap();
        assert_eq!(p.ligne_total, 4);
        assert_eq!(p.genres(), vec![GenreSuite::Ecart]);
        assert_eq!(p.lignes[0].formule, "=C5-B5");
        w.nommer_la_suite(&p);
        assert_eq!(w.input(0, c("A6")), "Écart");
        assert_eq!(w.value(0, c("C6")), Value::Number(10.0));
    }

    #[test]
    fn mots_et_taux_dans_la_langue_du_tableau() {
        for (ht, total, tva, ttc, taux) in [
            ("Net amount", "Total", "VAT", "Total incl. VAT", 0.20),
            ("Importe neto", "Total", "IVA", "Total con IVA", 0.21),
            ("Betrag netto", "Summe", "MwSt.", "Gesamt brutto", 0.19),
            ("Imponibile", "Totale", "IVA", "Totale IVA inclusa", 0.22),
            ("Valor sem IVA", "Total", "IVA", "Total com IVA", 0.23),
        ] {
            let mut w = wb(&[
                ("A1", "Item"),
                ("B1", "Qty"),
                ("C1", ht),
                ("A2", "x"),
                ("B2", "1"),
                ("C2", "100"),
                ("A3", "y"),
                ("B3", "1"),
                ("C3", "100"),
                ("A4", total),
                ("C4", "=SUM(C2:C3)"),
            ]);
            let p = w
                .suite_du_total(0, c("C4"), "fr")
                .unwrap_or_else(|| panic!("{ht}"));
            assert_eq!(p.lignes[0].taux, Some((1, taux)), "{ht}");
            w.nommer_la_suite(&p);
            assert_eq!(w.input(0, c("A5")), tva, "{ht}");
            assert_eq!(w.input(0, c("A6")), ttc, "{ht}");
            assert_eq!(
                w.value(0, c("C6")),
                Value::Number(200.0 * (1.0 + taux)),
                "{ht}"
            );
        }
        // Rien dans les intitulés : la langue de l'interface.
        let w = wb(&[
            ("A1", "Poste"),
            ("B1", "Budget"),
            ("C1", "Actual"),
            ("A2", "a"),
            ("B2", "1"),
            ("C2", "2"),
            ("A3", "b"),
            ("B3", "1"),
            ("C3", "2"),
            ("A4", "Total"),
            ("B4", "=SUM(B2:B3)"),
            ("C4", "=SUM(C2:C3)"),
        ]);
        let p = w.suite_du_total(0, c("C4"), "de").unwrap();
        // « Actual » trahit l'anglais.
        assert_eq!(p.lignes[0].intitule, "Variance");
    }

    #[test]
    fn sans_panique_aux_bords() {
        let w = devis();
        assert_eq!(w.suite_du_total(0, c("Z99"), "fr"), None);
        assert_eq!(w.suite_du_total(5, c("D5"), "fr"), None);
        assert_eq!(
            w.suite_du_total(0, CellRef::new(MAX_ROWS - 1, MAX_COLS - 1), "xx"),
            None
        );
        // Formule de total qui compte une plage au-dessus de l'en-tête.
        let w = wb(&[("A1", "=SOMME(A1:A3)")]);
        assert_eq!(w.suite_du_total(0, c("A1"), ""), None);
        let mut w = Workbook::new();
        let p = SuiteDuTotal {
            sheet: 3,
            entete: 0,
            ligne_total: 4,
            etiquette: 0,
            gauche: 0,
            droite: 1,
            lignes: vec![],
        };
        assert_eq!(w.nommer_la_suite(&p), 0);
        let p = SuiteDuTotal {
            sheet: 0,
            lignes: vec![LigneSuite {
                genre: GenreSuite::Tva,
                row: MAX_ROWS,
                col: 0,
                formule: "=1".into(),
                intitule: "TVA".into(),
                taux: Some((MAX_COLS, 0.2)),
            }],
            ..p
        };
        assert_eq!(w.nommer_la_suite(&p), 0);
        assert_eq!(debut_de_plage("=SUM($B$2:$B$9)", 1), Some(1));
        assert_eq!(debut_de_plage("=SUM(A2:B9)", 1), None);
        assert_eq!(debut_de_plage("12", 1), None);
    }
}
