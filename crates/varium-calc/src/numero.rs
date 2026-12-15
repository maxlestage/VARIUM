//! « La facture qui se numérote » : dans un classeur de factures, la cellule
//! « N° de facture » est reconnue (six langues) et Varium propose le numéro
//! qui suit le dernier classeur enregistré (`FAC-2026-014` → `FAC-2026-015`,
//! et `FAC-2027-001` quand l'année change) avec la date du jour, pour ne
//! jamais sauter ni répéter un numéro. Un numéro qui a déjà servi dans un
//! autre classeur est signalé.
//!
//! Le registre des numéros enregistrés ([`RegistreFactures`]) est gardé par
//! l'interface d'une séance à l'autre ; le moteur ne touche pas au disque.

use serde::{Deserialize, Serialize};

use crate::format::{CellFormat, NumberFormat};
use crate::import::{number_input, text_input};
use crate::refs::CellRef;
use crate::workbook::Workbook;

/// Zone fouillée pour trouver l'intitulé (en haut à gauche de chaque feuille).
const LIGNES_FOUILLEES: u32 = 40;
const COLONNES_FOUILLEES: u32 = 15;
/// Nombre de numéros gardés dans le registre (les plus anciens s'en vont).
pub const MAX_REGISTRE: usize = 500;

/// Un numéro de facture enregistré dans un classeur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NumeroEnregistre {
    /// Le numéro tel qu'il est écrit (`FAC-2026-014`).
    pub numero: String,
    /// Le classeur qui le porte (chemin du fichier).
    pub classeur: String,
    /// Date d'enregistrement (numéro de série).
    #[serde(default)]
    pub le: f64,
}

/// Registre des numéros de facture enregistrés, du plus ancien au plus récent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RegistreFactures {
    #[serde(default)]
    pub numeros: Vec<NumeroEnregistre>,
}

/// La cellule du numéro de facture reconnue dans un classeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CelluleNumero {
    pub sheet: usize,
    /// L'intitulé (« N° de facture »).
    pub intitule: CellRef,
    /// La cellule du numéro, juste à droite de l'intitulé.
    pub numero: CellRef,
    /// La cellule de la date de facture, si elle est reconnue à côté.
    pub date: Option<CellRef>,
}

/// Ce que « La facture qui se numérote » propose pour le classeur ouvert.
#[derive(Clone, Debug, PartialEq)]
pub struct PropositionNumero {
    pub cellule: CelluleNumero,
    /// Le numéro écrit en ce moment (peut être vide).
    pub actuel: String,
    /// Le numéro proposé.
    pub propose: String,
    /// Le dernier numéro enregistré de la même série, s'il y en a un.
    pub dernier: Option<NumeroEnregistre>,
    /// Le classeur qui porte déjà le numéro actuel, s'il a déjà servi.
    pub deja: Option<NumeroEnregistre>,
    /// La date de facture sera mise à la date du jour.
    pub date_du_jour: bool,
}

/// Minuscules sans accents ni ponctuation, mots séparés par une espace.
fn plier(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ß' => 's',
            // N°, N.º, Nª : le petit rond n'est pas un mot.
            'º' | 'ª' | '°' => ' ',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Mots qui disent « facture » dans les six langues.
const MOTS_FACTURE: [&str; 10] = [
    "facture",
    "rechnungs",
    "invoice",
    "factura",
    "rechnung",
    "fattura",
    "fatura",
    "rechnungsnummer",
    "rechnungsnr",
    "invoiceno",
];
/// Mots qui disent « numéro ».
const MOTS_NUMERO: [&str; 10] = [
    "n",
    "no",
    "nr",
    "nro",
    "num",
    "numero",
    "number",
    "nummer",
    "rechnungsnummer",
    "rechnungsnr",
];
/// Mots de liaison tolérés dans l'intitulé (« numéro DE la facture »).
const LIAISONS: [&str; 9] = ["de", "la", "du", "da", "della", "of", "der", "d", "ref"];
/// Intitulés de la date de facture (pliés).
const INTITULES_DATE: [&str; 16] = [
    "date",
    "date de facture",
    "date de la facture",
    "date facture",
    "date d emission",
    "invoice date",
    "date of invoice",
    "fecha",
    "fecha de factura",
    "fecha de emision",
    "datum",
    "rechnungsdatum",
    "data",
    "data fattura",
    "data della fattura",
    "data da fatura",
];

/// L'intitulé est-il celui d'un numéro de facture ? `facture_ailleurs` dit si
/// le haut de la feuille parle déjà de facture (alors « N° » seul suffit).
fn est_intitule_numero(texte: &str, facture_ailleurs: bool) -> bool {
    let p = plier(texte);
    let mots: Vec<&str> = p.split(' ').filter(|m| !m.is_empty()).collect();
    if mots.is_empty() || mots.len() > 5 {
        return false;
    }
    let numero = mots.iter().any(|m| MOTS_NUMERO.contains(m));
    let facture = mots.iter().any(|m| MOTS_FACTURE.contains(m));
    let tout_connu = mots
        .iter()
        .all(|m| MOTS_NUMERO.contains(m) || MOTS_FACTURE.contains(m) || LIAISONS.contains(m));
    numero && tout_connu && (facture || facture_ailleurs)
}

fn est_intitule_date(texte: &str) -> bool {
    INTITULES_DATE.contains(&plier(texte).as_str())
}

/// Groupes de chiffres d'un numéro : (début, fin) en octets.
fn groupes(numero: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut debut = None;
    for (i, c) in numero.char_indices() {
        match (c.is_ascii_digit(), debut) {
            (true, None) => debut = Some(i),
            (false, Some(d)) => {
                out.push((d, i));
                debut = None;
            }
            _ => {}
        }
    }
    if let Some(d) = debut {
        out.push((d, numero.len()));
    }
    out
}

/// Indice du groupe qui donne l'année (quatre chiffres entre 2000 et 2099),
/// seulement s'il y a un autre groupe pour le compteur.
fn groupe_annee(numero: &str, g: &[(usize, usize)]) -> Option<usize> {
    if g.len() < 2 {
        return None;
    }
    g.iter().position(|&(d, f)| {
        f - d == 4
            && numero[d..f]
                .parse::<u32>()
                .is_ok_and(|a| (2000..=2099).contains(&a))
    })
}

/// Indice du groupe compteur : le dernier qui n'est pas l'année.
fn groupe_compteur(g: &[(usize, usize)], annee: Option<usize>) -> Option<usize> {
    (0..g.len()).rev().find(|&i| Some(i) != annee)
}

/// La « série » d'un numéro : ce qui reste quand on enlève les chiffres
/// (`FAC-2026-014` et `fac-2027-001` sont de la même série).
pub fn serie(numero: &str) -> String {
    let mut out = String::new();
    let mut chiffre = false;
    for c in numero.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_digit() {
            if !chiffre {
                out.push('#');
            }
            chiffre = true;
        } else {
            out.push(c);
            chiffre = false;
        }
    }
    out
}

/// Clé d'ordre d'un numéro dans sa série : l'année d'abord, puis les groupes
/// de chiffres dans l'ordre (`014/2026` vient avant `001/2027`).
fn cle(numero: &str) -> Vec<u64> {
    let g = groupes(numero);
    let valeur = |&(d, f): &(usize, usize)| numero[d..f].parse::<u64>().unwrap_or(u64::MAX);
    let annee = groupe_annee(numero, &g);
    let mut out = Vec::with_capacity(g.len());
    if let Some(a) = annee {
        out.push(valeur(&g[a]));
    }
    out.extend(
        g.iter()
            .enumerate()
            .filter(|&(i, _)| Some(i) != annee)
            .map(|(_, x)| valeur(x)),
    );
    out
}

/// Remplace le groupe `(d, f)` de `numero` par `n` écrit sur au moins `f - d` chiffres.
fn remplacer(numero: &str, (d, f): (usize, usize), n: u64) -> String {
    let largeur = f - d;
    format!("{}{n:0largeur$}{}", &numero[..d], &numero[f..])
}

/// Le numéro qui suit `dernier` en `annee` : compteur + 1 en gardant les zéros
/// (`FAC-014` → `FAC-015`, `099` → `100`) ; quand le numéro porte une autre
/// année, l'année change et le compteur repart à 1 (`2026-014` → `2027-001`).
/// `None` si le numéro n'a pas de chiffres.
pub fn numero_suivant(dernier: &str, annee: i32) -> Option<String> {
    let dernier = dernier.trim();
    let g = groupes(dernier);
    let a = groupe_annee(dernier, &g);
    let c = groupe_compteur(&g, a)?;
    let (cd, cf) = g[c];
    let compteur: u64 = dernier[cd..cf].parse().ok()?;
    if let Some(a) = a {
        let (ad, af) = g[a];
        if dernier[ad..af] != annee.to_string() && (2000..=2099).contains(&annee) {
            // Les deux groupes sont remplacés de droite à gauche pour garder les positions.
            let annee = u64::try_from(annee).ok()?;
            let (premier, second) = if a < c {
                ((ad, af, annee), (cd, cf, 1))
            } else {
                ((cd, cf, 1), (ad, af, annee))
            };
            let s = remplacer(dernier, (second.0, second.1), second.2);
            return Some(remplacer(&s, (premier.0, premier.1), premier.2));
        }
    }
    Some(remplacer(dernier, (cd, cf), compteur.checked_add(1)?))
}

impl RegistreFactures {
    /// Retient le numéro porté par `classeur` (un classeur n'a qu'un numéro :
    /// le réenregistrer avec un autre numéro remplace l'ancien).
    pub fn retenir(&mut self, numero: &str, classeur: &str, le: f64) {
        let numero = numero.trim();
        if numero.is_empty() {
            return;
        }
        self.numeros.retain(|n| n.classeur != classeur);
        self.numeros.push(NumeroEnregistre {
            numero: numero.to_string(),
            classeur: classeur.to_string(),
            le,
        });
        if self.numeros.len() > MAX_REGISTRE {
            let trop = self.numeros.len() - MAX_REGISTRE;
            self.numeros.drain(..trop);
        }
    }

    /// Oublie les classeurs qui n'existent plus (fichier déplacé ou supprimé).
    pub fn oublier_absents(&mut self, existe: impl Fn(&str) -> bool) {
        self.numeros.retain(|n| existe(&n.classeur));
    }

    /// Le plus grand numéro enregistré de la même série que `modele`.
    pub fn dernier_de_la_serie(&self, modele: &str) -> Option<&NumeroEnregistre> {
        let s = serie(modele);
        self.numeros
            .iter()
            .filter(|n| serie(&n.numero) == s)
            .max_by(|a, b| cle(&a.numero).cmp(&cle(&b.numero)))
    }

    /// Le classeur (autre que `classeur`) qui porte déjà `numero`.
    pub fn deja_utilise(&self, numero: &str, classeur: Option<&str>) -> Option<&NumeroEnregistre> {
        let numero = numero.trim();
        if numero.is_empty() {
            return None;
        }
        self.numeros.iter().rev().find(|n| {
            n.numero.eq_ignore_ascii_case(numero) && Some(n.classeur.as_str()) != classeur
        })
    }
}

/// La date est-elle à remplacer par la date du jour ? Oui si elle est vide,
/// tapée à la main, ou une formule sans référence comme `=AUJOURDHUI()` (qui
/// changerait chaque fois qu'on rouvre la facture).
fn date_remplacable(saisie: &str) -> bool {
    let Some(formule) = saisie.strip_prefix('=') else {
        return true;
    };
    let f = formule.trim();
    f.strip_suffix("()")
        .is_some_and(|nom| !nom.is_empty() && nom.chars().all(|c| c.is_alphabetic() || c == '.'))
}

impl Workbook {
    /// Cherche la cellule « N° de facture » (en haut des feuilles) et la date à côté.
    pub fn numero_de_facture(&self) -> Option<CelluleNumero> {
        for (sheet, sh) in self.sheets.iter().enumerate() {
            let texte = |at: CellRef| -> Option<String> {
                let input = sh.cell(at)?.input.trim();
                (!input.is_empty() && !input.starts_with('='))
                    .then(|| input.strip_prefix('\'').unwrap_or(input).to_string())
            };
            let mut facture_ailleurs = false;
            let mut intitules = Vec::new();
            let mut dates = Vec::new();
            for row in 0..LIGNES_FOUILLEES {
                for col in 0..COLONNES_FOUILLEES {
                    let at = CellRef::new(row, col);
                    let Some(t) = texte(at) else { continue };
                    let p = plier(&t);
                    if p.split(' ').any(|m| MOTS_FACTURE.contains(&m)) {
                        facture_ailleurs = true;
                    }
                    if col + 1 < COLONNES_FOUILLEES && p.split(' ').count() <= 5 {
                        intitules.push((at, t.clone()));
                    }
                    if est_intitule_date(&t) {
                        dates.push(at);
                    }
                }
            }
            let Some(&(intitule, _)) = intitules
                .iter()
                .find(|(_, t)| est_intitule_numero(t, facture_ailleurs))
            else {
                continue;
            };
            let numero = CellRef::new(intitule.row, intitule.col + 1);
            // Le numéro ne doit pas être lui-même un intitulé ou une formule.
            if sh.cell(numero).is_some_and(|c| c.input.starts_with('=')) {
                continue;
            }
            // La date la plus proche : même colonne d'intitulé, quelques lignes
            // autour, ou sur la même ligne.
            let date = dates
                .iter()
                .filter(|d| {
                    (d.col == intitule.col && d.row.abs_diff(intitule.row) <= 4)
                        || (d.row == intitule.row && d.col != intitule.col)
                })
                .min_by_key(|d| d.row.abs_diff(intitule.row) * 10 + d.col.abs_diff(intitule.col))
                .map(|d| CellRef::new(d.row, d.col + 1))
                .filter(|v| *v != numero);
            return Some(CelluleNumero {
                sheet,
                intitule,
                numero,
                date,
            });
        }
        None
    }

    /// Le numéro écrit dans la cellule du numéro de facture.
    pub fn numero_ecrit(&self, c: &CelluleNumero) -> String {
        self.display(c.sheet, c.numero).trim().to_string()
    }

    /// Ce que « La facture qui se numérote » propose, compte tenu du registre
    /// des numéros enregistrés. `classeur` est le fichier du classeur ouvert
    /// (aucun s'il n'est pas encore enregistré), `annee` l'année en cours.
    pub fn proposer_numero(
        &self,
        registre: &RegistreFactures,
        classeur: Option<&str>,
        annee: i32,
    ) -> Option<PropositionNumero> {
        let cellule = self.numero_de_facture()?;
        let actuel = self.numero_ecrit(&cellule);
        // Le classeur rouvert porte le numéro qu'on lui connaît : rien à dire.
        if let Some(c) = classeur
            && registre
                .numeros
                .iter()
                .any(|n| n.classeur == c && n.numero.eq_ignore_ascii_case(&actuel))
        {
            return None;
        }
        let deja = registre.deja_utilise(&actuel, classeur).cloned();
        let meme_serie = if actuel.is_empty() {
            None
        } else {
            registre.dernier_de_la_serie(&actuel)
        };
        let (dernier, propose) = match (meme_serie, registre.numeros.last()) {
            (Some(d), _) => {
                if !(actuel.is_empty() || deja.is_some() || cle(&actuel) <= cle(&d.numero)) {
                    // En avance sur le registre et jamais utilisé : rien à dire.
                    return None;
                }
                (Some(d.clone()), numero_suivant(&d.numero, annee)?)
            }
            // Pas de numéro de cette série (le modèle « 2026-001 » dans un
            // registre de « FAC-… ») : la suite du plus récent.
            (None, Some(d)) => (Some(d.clone()), numero_suivant(&d.numero, annee)?),
            // Registre vide : seulement l'année à mettre à jour (le modèle
            // « 2026-001 » ouvert en 2027).
            (None, None) => {
                let g = groupes(&actuel);
                let a = groupe_annee(&actuel, &g)?;
                let (d, f) = g[a];
                if actuel[d..f] == annee.to_string() {
                    return None;
                }
                let precedent = remplacer(&actuel, (d, f), u64::try_from(annee).ok()?);
                let c = groupe_compteur(&g, Some(a))?;
                (None, remplacer(&precedent, g[c], 1))
            }
        };
        if propose.eq_ignore_ascii_case(&actuel) {
            return None;
        }
        let date_du_jour = cellule
            .date
            .is_some_and(|d| date_remplacable(self.input(cellule.sheet, d)));
        Some(PropositionNumero {
            cellule,
            actuel,
            propose,
            dernier,
            deja,
            date_du_jour,
        })
    }

    /// Écrit le numéro proposé et, s'il y a lieu, la date du jour (`aujourd_hui`
    /// en numéro de série) au format date.
    pub fn prendre_numero(&mut self, p: &PropositionNumero, aujourd_hui: f64) {
        let c = p.cellule;
        self.set_input(c.sheet, c.numero, &text_input(&p.propose));
        if p.date_du_jour
            && let Some(d) = c.date
        {
            let f = self.format(c.sheet, d);
            if f.number != NumberFormat::Date {
                self.set_format(
                    c.sheet,
                    d,
                    CellFormat {
                        number: NumberFormat::Date,
                        ..f
                    },
                );
            }
            self.set_input(
                c.sheet,
                d,
                &number_input(aujourd_hui.floor(), NumberFormat::Date),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::date_serial;
    use crate::value::Value;
    use varium_core::Lang;

    #[test]
    fn numero_suivant_garde_les_zeros_et_change_d_annee() {
        assert_eq!(
            numero_suivant("FAC-2026-014", 2026).as_deref(),
            Some("FAC-2026-015")
        );
        assert_eq!(
            numero_suivant("FAC-2026-014", 2027).as_deref(),
            Some("FAC-2027-001")
        );
        assert_eq!(
            numero_suivant("014/2026", 2027).as_deref(),
            Some("001/2027")
        );
        assert_eq!(numero_suivant("F099", 2026).as_deref(), Some("F100"));
        assert_eq!(numero_suivant("12", 2026).as_deref(), Some("13"));
        assert_eq!(numero_suivant("2026001", 2027).as_deref(), Some("2026002"));
        assert_eq!(numero_suivant("Facture", 2026), None);
        assert_eq!(numero_suivant("99999999999999999999999", 2026), None);
    }

    #[test]
    fn series_et_ordre() {
        assert_eq!(serie("FAC-2026-014"), serie("fac-2027-001"));
        assert_ne!(serie("FAC-2026-014"), serie("DEV-2026-014"));
        assert!(cle("014/2026") < cle("001/2027"));
        assert!(cle("FAC-2026-009") < cle("FAC-2026-010"));
    }

    #[test]
    fn intitules_dans_les_six_langues() {
        for t in [
            "N° de facture",
            "Facture n°",
            "Numéro de facture",
            "Invoice No.",
            "Invoice number",
            "N.º de factura",
            "Número de factura",
            "Rechnungsnummer",
            "Rechnungs-Nr.",
            "Numero fattura",
            "Fattura n.",
            "Número da fatura",
            "Fatura n.º",
        ] {
            assert!(est_intitule_numero(t, false), "{t}");
        }
        // « N° » seul ne suffit que dans une feuille qui parle de facture.
        assert!(!est_intitule_numero("N°", false));
        assert!(est_intitule_numero("N°", true));
        assert!(!est_intitule_numero("Nom du client", true));
        assert!(!est_intitule_numero("Numéro de téléphone", true));
        assert!(est_intitule_date("Date de la facture"));
        assert!(est_intitule_date("Rechnungsdatum"));
    }

    fn registre(numeros: &[(&str, &str)]) -> RegistreFactures {
        let mut r = RegistreFactures::default();
        for (n, c) in numeros {
            r.retenir(n, c, 46_000.0);
        }
        r
    }

    #[test]
    fn modele_facture_reconnu_et_numero_propose() {
        for lang in [Lang::Fr, Lang::En, Lang::Es, Lang::De, Lang::It, Lang::Pt] {
            let wb = Workbook::from_template("facture", lang).unwrap();
            let c = wb.numero_de_facture().unwrap_or_else(|| panic!("{lang:?}"));
            assert_eq!(c.numero, CellRef::new(1, 1), "{lang:?}");
            assert_eq!(c.date, Some(CellRef::new(2, 1)), "{lang:?}");
        }
        let wb = Workbook::from_template("facture", Lang::Fr).unwrap();
        let r = registre(&[("2026-007", "/f/a.json"), ("2026-012", "/f/b.json")]);
        let p = wb.proposer_numero(&r, None, 2026).unwrap();
        assert_eq!(p.actuel, "2026-001");
        assert_eq!(p.propose, "2026-013");
        assert_eq!(p.dernier.unwrap().numero, "2026-012");
        assert!(p.date_du_jour, "=AUJOURDHUI() devient la date du jour");
        // Le modèle ouvert l'année suivante, registre vide : l'année seule.
        let p = wb
            .proposer_numero(&RegistreFactures::default(), None, 2027)
            .unwrap();
        assert_eq!(p.propose, "2027-001");
        assert!(
            wb.proposer_numero(&RegistreFactures::default(), None, 2026)
                .is_none()
        );
        // Registre d'une autre série : la suite du plus récent.
        let r = registre(&[("FAC-2026-041", "/f/c.json")]);
        let p = wb.proposer_numero(&r, None, 2026).unwrap();
        assert_eq!(p.propose, "FAC-2026-042");
    }

    #[test]
    fn prendre_numero_ecrit_le_numero_et_fige_la_date() {
        let mut wb = Workbook::from_template("facture", Lang::Fr).unwrap();
        let r = registre(&[("2026-012", "/f/b.json")]);
        let p = wb.proposer_numero(&r, None, 2026).unwrap();
        let jour = date_serial(2026, 12, 15);
        wb.prendre_numero(&p, jour);
        assert_eq!(
            wb.value(0, CellRef::new(1, 1)),
            Value::Text("2026-013".into())
        );
        assert_eq!(wb.value(0, CellRef::new(2, 1)), Value::Number(jour));
        assert!(!wb.input(0, CellRef::new(2, 1)).starts_with('='));
        // L'échéance (=B3+30) suit.
        assert_eq!(wb.value(0, CellRef::new(3, 1)), Value::Number(jour + 30.0));
        // Une fois pris, plus rien à proposer.
        assert!(wb.proposer_numero(&r, None, 2026).is_none());
    }

    #[test]
    fn numero_deja_servi_et_classeur_rouvert() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellRef::new(0, 0), "Facture");
        wb.set_input(0, CellRef::new(2, 0), "Facture n°");
        wb.set_input(0, CellRef::new(2, 1), "FAC-2026-014");
        let r = registre(&[("FAC-2026-013", "/f/a.json"), ("FAC-2026-014", "/f/b.json")]);
        // Rouvert depuis son propre fichier : rien.
        assert!(wb.proposer_numero(&r, Some("/f/b.json"), 2026).is_none());
        // Copié sous un autre nom : le numéro a déjà servi.
        let p = wb.proposer_numero(&r, Some("/f/c.json"), 2026).unwrap();
        assert_eq!(p.deja.as_ref().unwrap().classeur, "/f/b.json");
        assert_eq!(p.propose, "FAC-2026-015");
        assert!(!p.date_du_jour, "pas de cellule de date");
        // En avance sur le registre et jamais utilisé : rien à dire.
        wb.set_input(0, CellRef::new(2, 1), "FAC-2026-020");
        assert!(wb.proposer_numero(&r, Some("/f/c.json"), 2026).is_none());
        // Vide : le suivant du plus récent.
        wb.set_input(0, CellRef::new(2, 1), "");
        let p = wb.proposer_numero(&r, None, 2026).unwrap();
        assert_eq!(p.propose, "FAC-2026-015");
    }

    #[test]
    fn registre_un_numero_par_classeur() {
        let mut r = registre(&[("FAC-1", "/a"), ("FAC-2", "/b")]);
        r.retenir("FAC-3", "/a", 0.0);
        assert_eq!(r.numeros.len(), 2);
        assert_eq!(r.dernier_de_la_serie("FAC-9").unwrap().numero, "FAC-3");
        r.oublier_absents(|c| c == "/b");
        assert_eq!(r.numeros.len(), 1);
        for i in 0..(MAX_REGISTRE + 10) {
            r.retenir(&format!("N-{i}"), &format!("/x{i}"), 0.0);
        }
        assert_eq!(r.numeros.len(), MAX_REGISTRE);
        // Les anciens fichiers de réglages (sans date) restent lisibles.
        let ancien: RegistreFactures =
            serde_json::from_str(r#"{"numeros":[{"numero":"F-1","classeur":"/a"}]}"#).unwrap();
        assert_eq!(ancien.numeros[0].le, 0.0);
        let vide: RegistreFactures = serde_json::from_str("{}").unwrap();
        assert!(vide.numeros.is_empty());
    }

    #[test]
    fn pas_de_panique_sur_des_saisies_bizarres() {
        for n in [
            "",
            "-",
            "é9é",
            "N°",
            "２０２６-01",
            "2026",
            "0000-0000",
            "9999-2026-9999",
        ] {
            let _ = numero_suivant(n, 2026);
            let _ = cle(n);
            let _ = serie(n);
        }
        assert!(date_remplacable("=AUJOURDHUI()"));
        assert!(date_remplacable("=TODAY()"));
        assert!(date_remplacable("15/12/2026"));
        assert!(!date_remplacable("=B3+30"));
    }
}
