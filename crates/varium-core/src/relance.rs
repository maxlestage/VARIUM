//! « Relance automatique » : quand une facture ou un devis part par courriel avec
//! « Prêt à envoyer », Varium retient l'envoi (date, destinataire, numéro, montant,
//! champs du document) ; quinze jours plus tard, le centre de démarrage propose
//! « Relancer Marc pour le devis n° 3 ? » et prépare le courriel de relance — ou,
//! pour une facture, la lettre « Relance de facture » déjà remplie avec les champs du
//! document d'origine.
//!
//! Tout est pur ici : la date du jour est passée en paramètre (`Jour`), l'interface
//! garde la liste des envois dans ses préférences.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::envoi::Courriel;
use crate::lang::Lang;
use crate::render::{Values, VarType};

/// Délai, en jours, avant de proposer une relance.
pub const DELAI: i64 = 15;

/// Nombre d'envois gardés au plus (les plus anciens déjà réglés partent d'abord).
const MAX_ENVOIS: usize = 200;

/// Un jour du calendrier, compté depuis le 1er janvier 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Jour(pub i64);

impl Jour {
    /// Aujourd'hui (temps universel).
    pub fn aujourdhui() -> Jour {
        let s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        Jour(s.div_euclid(86_400))
    }

    /// Depuis une date ISO `AAAA-MM-JJ`.
    pub fn depuis_iso(s: &str) -> Option<Jour> {
        let (y, m, d) = crate::filters::parse_date(s)?;
        Some(Jour(jours_depuis_civil(
            i64::from(y),
            i64::from(m),
            i64::from(d),
        )))
    }

    /// La date ISO `AAAA-MM-JJ`.
    pub fn iso(self) -> String {
        let (y, m, d) = civil_depuis_jours(self.0);
        format!("{y:04}-{m:02}-{d:02}")
    }

    pub fn plus(self, jours: i64) -> Jour {
        Jour(self.0 + jours)
    }

    /// La date en toutes lettres dans la langue `lang` (« 28 novembre 2026 »).
    pub fn en_lettres(self, lang: Lang) -> String {
        let (y, m, d) = civil_depuis_jours(self.0);
        crate::lang::with_lang(lang, || {
            crate::filters::format_date((y as i32, m, d), "long")
        })
    }
}

// Algorithmes de Howard Hinnant (calendrier grégorien proleptique).
fn jours_depuis_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let ere = y.div_euclid(400);
    let yoe = y - ere * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    ere * 146_097 + doe - 719_468
}

fn civil_depuis_jours(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let ere = z.div_euclid(146_097);
    let doe = z - ere * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + ere * 400 + i64::from(m <= 2), m, d)
}

/// Ce qu'on relance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre {
    #[default]
    Facture,
    Devis,
}

/// Une facture ou un devis envoyé, en attente de règlement ou de réponse.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Envoi {
    pub genre: Genre,
    /// Numéro (« 3 », « 2026-014 ») ; vide s'il n'a pas été trouvé.
    pub numero: String,
    /// Le client tel qu'on l'appelle (« Marc », « Atelier Dupuis ») ; jamais vide.
    pub client: String,
    /// Adresse du destinataire.
    pub a: String,
    /// Titre du document.
    pub titre: String,
    /// Montant tel que saisi dans le document (« 1200 »), vide sinon.
    pub montant: String,
    /// Date du document (ISO), sinon celle de l'envoi.
    pub date_document: String,
    /// Date de l'envoi (ISO).
    pub envoye_le: String,
    /// Date à partir de laquelle la relance est proposée (ISO).
    pub rappel_le: String,
    pub langue: Lang,
    /// Fichier du document d'origine (`.varium.json`), s'il était enregistré.
    pub fichier: String,
    /// Les champs du document d'origine, pour remplir la lettre de relance.
    pub valeurs: BTreeMap<String, String>,
    /// Relances déjà faites.
    pub relances: u32,
    /// Réglée, acceptée ou abandonnée : plus de rappel.
    pub clos: bool,
}

impl Envoi {
    /// Faut-il proposer la relance aujourd'hui ?
    pub fn a_relancer(&self, aujourdhui: Jour) -> bool {
        !self.clos && Jour::depuis_iso(&self.rappel_le).is_some_and(|j| j <= aujourdhui)
    }

    /// Jours écoulés depuis l'envoi.
    pub fn jours_depuis_envoi(&self, aujourdhui: Jour) -> i64 {
        Jour::depuis_iso(&self.envoye_le).map_or(0, |j| (aujourdhui.0 - j.0).max(0))
    }

    /// La relance vient d'être faite : prochain rappel dans `DELAI` jours.
    pub fn relancee(&mut self, aujourdhui: Jour) {
        self.relances += 1;
        self.rappel_le = aujourdhui.plus(DELAI).iso();
    }

    /// « Me le rappeler dans `jours` jours ».
    pub fn reporter(&mut self, aujourdhui: Jour, jours: i64) {
        self.rappel_le = aujourdhui.plus(jours.max(1)).iso();
    }

    /// Même affaire qu'`autre` (renvoi du même document) ?
    fn meme_affaire(&self, autre: &Envoi) -> bool {
        if self.genre != autre.genre || !self.a.eq_ignore_ascii_case(&autre.a) {
            return false;
        }
        if !self.numero.is_empty() || !autre.numero.is_empty() {
            return self.numero == autre.numero;
        }
        self.titre == autre.titre
    }
}

/// Ajoute un envoi au suivi : un renvoi de la même facture (même destinataire, même
/// numéro) remplace l'ancien et repart pour quinze jours ; la liste reste bornée.
pub fn ajouter(envois: &mut Vec<Envoi>, e: Envoi) {
    envois.retain(|x| !x.meme_affaire(&e));
    envois.push(e);
    while envois.len() > MAX_ENVOIS {
        let i = envois.iter().position(|x| x.clos).unwrap_or(0);
        envois.remove(i);
    }
}

/// Les indices des envois à relancer aujourd'hui, du plus ancien au plus récent.
pub fn a_relancer(envois: &[Envoi], aujourdhui: Jour) -> Vec<usize> {
    let mut v: Vec<usize> = (0..envois.len())
        .filter(|&i| envois[i].a_relancer(aujourdhui))
        .collect();
    v.sort_by_key(|&i| Jour::depuis_iso(&envois[i].rappel_le));
    v
}

// ---------------------------------------------------------------------------------
// Reconnaître une facture ou un devis
// ---------------------------------------------------------------------------------

const MOTS_FACTURE: &[&str] = &[
    "facture", "invoice", "factura", "rechnung", "fattura", "fatura",
];
const MOTS_DEVIS: &[&str] = &[
    "devis",
    "quote",
    "quotation",
    "estimate",
    "presupuesto",
    "cotización",
    "cotizacion",
    "angebot",
    "kostenvoranschlag",
    "preventivo",
    "orçamento",
    "orcamento",
];
/// Une lettre de relance n'est pas elle-même suivie (c'est l'envoi d'origine qui
/// l'est).
const MOTS_RELANCE: &[&str] = &[
    "relance",
    "rappel",
    "reminder",
    "recordatorio",
    "zahlungserinnerung",
    "mahnung",
    "erinnerung",
    "sollecito",
    "lembrete",
];
const MOTS_NUMERO: &[&str] = &[
    "n°", "nº", "n.º", "n.°", "no.", "no", "nr.", "nr", "n.", "#", "numéro", "numero", "número",
    "number", "nummer", "num", "num.", "ref", "ref.", "réf.", "réf",
];

fn mots(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .collect()
}

fn genre_des_mots(m: &[String]) -> Option<Genre> {
    if m.iter().any(|w| MOTS_RELANCE.contains(&w.as_str())) {
        return None;
    }
    let f = m.iter().position(|w| MOTS_FACTURE.contains(&w.as_str()));
    let d = m.iter().position(|w| MOTS_DEVIS.contains(&w.as_str()));
    match (f, d) {
        (Some(f), Some(d)) => Some(if d < f { Genre::Devis } else { Genre::Facture }),
        (Some(_), None) => Some(Genre::Facture),
        (None, Some(_)) => Some(Genre::Devis),
        (None, None) => None,
    }
}

/// Le genre du document : d'après le titre, sinon le début du texte (ses premiers
/// mots : en-tête et intitulé), sinon les noms de ses champs. `None` pour une lettre
/// de relance ou un document ordinaire.
pub fn genre(titre: &str, texte: &str, valeurs: &Values) -> Option<Genre> {
    let t = mots(titre);
    if t.iter().any(|w| MOTS_RELANCE.contains(&w.as_str())) {
        return None;
    }
    if let Some(g) = genre_des_mots(&t) {
        return Some(g);
    }
    let debut: Vec<String> = mots(texte).into_iter().take(60).collect();
    if debut.iter().any(|w| MOTS_RELANCE.contains(&w.as_str())) {
        return None;
    }
    if let Some(g) = genre_des_mots(&debut) {
        return Some(g);
    }
    let noms: Vec<String> = valeurs
        .values
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .flat_map(|(n, _)| mots(&n.replace('_', " ")))
        .collect();
    genre_des_mots(&noms)
}

/// Un numéro plausible : des chiffres, éventuellement des lettres, `-`, `/`, `.`.
fn numero_plausible(s: &str) -> Option<String> {
    let s = s
        .trim()
        .trim_start_matches([':', '#'])
        .trim()
        .trim_end_matches(['.', ',', ';', ':', ')', '»', '"']);
    let ok = !s.is_empty()
        && s.chars().count() <= 24
        && s.chars().any(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/' | '.' | '_'));
    // « 12/11/2026 » est une date, pas un numéro.
    let parties: Vec<&str> = s.split(['/', '.']).collect();
    let date = parties.len() == 3
        && parties
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    (ok && !date).then(|| s.to_string())
}

/// Le numéro : un champ qui le désigne (`numero_facture`, `invoice_number`,
/// `facture`…), sinon « n° 3 » après le mot facture/devis dans le titre ou le texte.
pub fn numero(titre: &str, texte: &str, valeurs: &Values, g: Genre) -> String {
    let mots_genre = match g {
        Genre::Facture => MOTS_FACTURE,
        Genre::Devis => MOTS_DEVIS,
    };
    // Les champs : d'abord ceux qui nomment le genre, puis « numero » tout court.
    let mut champs: Vec<(u8, String)> = Vec::new();
    for (nom, val) in &valeurs.values {
        let m = mots(&nom.replace('_', " "));
        let parle_genre = m.iter().any(|w| mots_genre.contains(&w.as_str()));
        let parle_numero = m.iter().any(|w| {
            matches!(
                w.as_str(),
                "numero"
                    | "número"
                    | "numéro"
                    | "number"
                    | "nummer"
                    | "num"
                    | "no"
                    | "nr"
                    | "n"
                    | "ref"
                    | "réf"
                    | "reference"
                    | "référence"
            )
        });
        let rang = match (parle_genre, parle_numero) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            _ => continue,
        };
        if valeurs.ty(nom) == VarType::Date || valeurs.ty(nom) == VarType::Money {
            continue;
        }
        if let Some(n) = numero_plausible(val) {
            champs.push((rang, n));
        }
    }
    champs.sort_by_key(|c| c.0);
    if let Some((_, n)) = champs.into_iter().next() {
        return n;
    }
    for s in [titre, texte] {
        if let Some(n) = numero_dans(s, mots_genre) {
            return n;
        }
    }
    String::new()
}

/// « Facture n° 2026-014 », « Devis #3 », « Rechnung Nr. 45 », « Invoice 12 ».
fn numero_dans(s: &str, mots_genre: &[&str]) -> Option<String> {
    let jetons: Vec<&str> = s.split_whitespace().take(400).collect();
    for (i, j) in jetons.iter().enumerate() {
        let l = j.to_lowercase();
        let base = l.trim_matches(|c: char| !c.is_alphanumeric());
        if !mots_genre.contains(&base) {
            continue;
        }
        // « Devis n°3 » : le numéro collé au signe.
        let mut k = i + 1;
        let mut suivants = jetons.get(k).map(|t| t.to_lowercase());
        if let Some(t) = &suivants {
            for p in MOTS_NUMERO {
                if t != p
                    && let Some(reste) = t.strip_prefix(p)
                    && let Some(n) = numero_plausible(reste)
                {
                    // Garder la casse d'origine.
                    let orig = jetons[k];
                    let n = orig
                        .get(orig.len() - reste.len()..)
                        .and_then(numero_plausible)
                        .unwrap_or(n);
                    return Some(n);
                }
            }
            if MOTS_NUMERO.contains(&t.trim_end_matches(':')) {
                k += 1;
                // « N° : F-88 » : les deux-points isolés ne comptent pas.
                if jetons.get(k).is_some_and(|t| *t == ":") {
                    k += 1;
                }
                suivants = jetons.get(k).map(|t| t.to_string());
            } else {
                suivants = Some(jetons[k].to_string());
            }
        }
        if let Some(n) = suivants.as_deref().and_then(numero_plausible) {
            return Some(n);
        }
    }
    None
}

const MOTS_CLIENT: &[&str] = &[
    "client",
    "cliente",
    "customer",
    "destinataire",
    "recipient",
    "destinatario",
    "kunde",
    "kundin",
    "empfänger",
    "empfaenger",
];
const MOTS_EXPEDITEUR: &[&str] = &[
    "exp",
    "expediteur",
    "expéditeur",
    "sender",
    "from",
    "moi",
    "mon",
    "ma",
    "my",
    "auteur",
    "author",
    "remitente",
    "absender",
    "mittente",
    "remetente",
    "emetteur",
    "émetteur",
    "vendeur",
    "seller",
    "fournisseur",
    "supplier",
];
const MOTS_PAS_UN_NOM: &[&str] = &[
    "adresse",
    "address",
    "dirección",
    "direccion",
    "anschrift",
    "indirizzo",
    "morada",
    "endereço",
    "mail",
    "email",
    "courriel",
    "tel",
    "téléphone",
    "telephone",
    "phone",
    "ville",
    "city",
    "cp",
    "siret",
    "tva",
    "vat",
];

/// Comment appeler le client : un champ « client », « nom_client », « destinataire »
/// (en évitant l'expéditeur, les adresses et téléphones), sinon le nom tiré de son
/// adresse électronique (« marc.dupont@… » → « Marc Dupont »).
pub fn client(valeurs: &Values, a: &str) -> String {
    let mut candidats: Vec<(u8, &str, String)> = Vec::new();
    for (nom, val) in &valeurs.values {
        let m = mots(&nom.replace('_', " "));
        let v = val.lines().next().unwrap_or("").trim();
        if v.is_empty() || crate::render::is_email(v) || valeurs.ty(nom) != VarType::Text {
            continue;
        }
        if !m.iter().any(|w| MOTS_CLIENT.contains(&w.as_str()))
            || m.iter().any(|w| {
                MOTS_EXPEDITEUR.contains(&w.as_str()) || MOTS_PAS_UN_NOM.contains(&w.as_str())
            })
        {
            continue;
        }
        let nomme = m.iter().any(|w| {
            matches!(
                w.as_str(),
                "nom" | "name" | "nombre" | "nome" | "prenom" | "prénom"
            )
        });
        let entreprise = m.iter().any(|w| {
            matches!(
                w.as_str(),
                "societe" | "société" | "company" | "entreprise" | "empresa" | "firma" | "azienda"
            )
        });
        let rang = if nomme {
            0
        } else if entreprise {
            2
        } else {
            1
        };
        candidats.push((rang, nom, v.chars().take(80).collect()));
    }
    candidats.sort_by_key(|c| c.0);
    if let Some(c) = candidats.into_iter().next() {
        return c.2;
    }
    let local = a.trim().split('@').next().unwrap_or("");
    let nom: Vec<String> = local
        .split(['.', '_', '-', '+'])
        .filter(|p| !p.is_empty() && p.chars().all(char::is_alphabetic))
        .map(|p| {
            let mut c = p.chars();
            c.next().map_or(String::new(), |f| {
                f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()
            })
        })
        .collect();
    if nom.is_empty() || ["contact", "info", "factures", "compta", "admin"].contains(&local) {
        a.trim().to_string()
    } else {
        nom.join(" ")
    }
}

/// Le montant : un champ « total » (TTC d'abord), sinon la ligne « Total TTC : … »
/// du texte (un total calculé par formule), sinon un champ monétaire, sinon un champ
/// « montant / amount… ».
fn montant(valeurs: &Values, texte: &str) -> String {
    let mut c: Vec<(u8, String)> = Vec::new();
    for (nom, val) in &valeurs.values {
        if crate::filters::parse_number(val).is_none() {
            continue;
        }
        let m = mots(&nom.replace('_', " "));
        let a = |l: &[&str]| m.iter().any(|w| l.contains(&w.as_str()));
        let rang = if a(&["ttc", "gross"]) || (a(&["total"]) && a(&["ttc", "general", "général"]))
        {
            0
        } else if a(&["total", "summe", "totale"]) {
            1
        } else if valeurs.ty(nom) == VarType::Money {
            2
        } else if a(&[
            "montant", "amount", "importe", "betrag", "importo", "montante",
        ]) {
            3
        } else {
            continue;
        };
        if a(&["ht", "net", "tva", "vat", "remise", "acompte"]) && rang > 0 {
            c.push((rang + 4, val.trim().to_string()));
        } else {
            c.push((rang, val.trim().to_string()));
        }
    }
    if let Some(t) = total_du_texte(texte) {
        // Entre les champs « total » et les champs monétaires (prix unitaires…) ; à
        // rang égal, un champ « total » nommé l'emporte (tri stable).
        c.push((1, t));
    }
    c.sort_by_key(|x| x.0);
    c.into_iter().next().map(|x| x.1).unwrap_or_default()
}

/// Le total à payer lu dans le texte : la dernière ligne « Total TTC », « Net à
/// payer », « Amount due »… (à défaut « Total » sans HT ni TVA), son nombre ramené à
/// `1764.00`.
fn total_du_texte(texte: &str) -> Option<String> {
    const A_PAYER: &[&str] = &[
        "total ttc",
        "net à payer",
        "net a payer",
        "montant ttc",
        "à payer",
        "amount due",
        "total due",
        "grand total",
        "balance due",
        "total a pagar",
        "importe total",
        "gesamtbetrag",
        "zu zahlen",
        "totale da pagare",
        "totale ivato",
        "total a pagar",
    ];
    const SOUS_TOTAL: &[&str] = &[
        "ht",
        "hors taxe",
        "tva",
        "vat",
        "subtotal",
        "sous-total",
        "net",
        "iva",
        "mwst",
        "netto",
        "imponibile",
    ];
    let mut meilleur: Option<(u8, String)> = None;
    for ligne in texte.lines() {
        let l = ligne.to_lowercase();
        let rang = if A_PAYER.iter().any(|m| l.contains(m)) {
            0
        } else if mots(&l)
            .iter()
            .any(|w| matches!(w.as_str(), "total" | "totale" | "summe" | "gesamt"))
            && !mots(&l).iter().any(|w| SOUS_TOTAL.contains(&w.as_str()))
        {
            1
        } else {
            continue;
        };
        // Le nombre après les deux-points (ou en fin de ligne).
        let apres = ligne.rsplit_once(':').map_or(ligne, |(_, a)| a);
        let Some(n) = nombre_normalise(apres) else {
            continue;
        };
        if meilleur.as_ref().is_none_or(|(r, _)| rang <= *r) {
            meilleur = Some((rang, n));
        }
    }
    meilleur.map(|m| m.1)
}

/// « 1 764,00 € », « $1,764.00 », « 1.764,00 EUR » → « 1764.00 ».
fn nombre_normalise(s: &str) -> Option<String> {
    let brut: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| {
            c.is_ascii_digit() || matches!(c, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}' | '\'')
        })
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
        .collect();
    let brut = brut.trim_end_matches(['.', ',']);
    if brut.is_empty() {
        return None;
    }
    let dernier = brut.rfind([',', '.']);
    let n = match dernier {
        // Deux chiffres ou moins après le dernier séparateur : c'est la décimale.
        Some(i) if brut.len() - i - 1 <= 2 => {
            let entier: String = brut[..i].chars().filter(char::is_ascii_digit).collect();
            format!(
                "{}.{}",
                if entier.is_empty() { "0" } else { &entier },
                &brut[i + 1..]
            )
        }
        _ => brut.chars().filter(char::is_ascii_digit).collect(),
    };
    n.parse::<f64>().ok().map(|_| n)
}

/// La date du document : un champ date qui parle de facture/devis/émission, sinon le
/// premier champ date.
fn date_document(valeurs: &Values) -> Option<String> {
    let mut c: Vec<(u8, String)> = Vec::new();
    for (nom, val) in &valeurs.values {
        if Jour::depuis_iso(val).is_none() {
            continue;
        }
        let m = mots(&nom.replace('_', " "));
        let a = |l: &[&str]| m.iter().any(|w| l.contains(&w.as_str()));
        let rang = if a(MOTS_FACTURE) || a(MOTS_DEVIS) || a(&["emission", "émission", "issue"]) {
            0
        } else if a(&[
            "echeance",
            "échéance",
            "due",
            "validite",
            "validité",
            "livraison",
        ]) {
            continue;
        } else {
            1
        };
        c.push((rang, val.trim().to_string()));
    }
    c.sort_by_key(|x| x.0);
    c.into_iter().next().map(|x| x.1)
}

/// L'envoi à suivre si le document est une facture ou un devis ; `None` sinon.
/// `texte` est le texte brut du document, `a` l'adresse du destinataire.
#[allow(clippy::too_many_arguments)]
pub fn suivre(
    titre: &str,
    texte: &str,
    valeurs: &Values,
    langue: Lang,
    a: &str,
    fichier: &str,
    aujourdhui: Jour,
) -> Option<Envoi> {
    let g = genre(titre, texte, valeurs)?;
    let a = a.trim().to_string();
    Some(Envoi {
        genre: g,
        numero: numero(titre, texte, valeurs, g),
        client: client(valeurs, &a),
        titre: titre.trim().to_string(),
        montant: montant(valeurs, texte),
        date_document: date_document(valeurs).unwrap_or_else(|| aujourdhui.iso()),
        envoye_le: aujourdhui.iso(),
        rappel_le: aujourdhui.plus(DELAI).iso(),
        langue,
        fichier: fichier.to_string(),
        valeurs: valeurs
            .values
            .iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        relances: 0,
        clos: false,
        a,
    })
}

// ---------------------------------------------------------------------------------
// Le courriel et la lettre de relance
// ---------------------------------------------------------------------------------

/// « n° 3 » dans la langue `lang` (vide sans numéro).
fn reference(e: &Envoi) -> String {
    if e.numero.is_empty() {
        return String::new();
    }
    let p = match e.langue {
        Lang::Fr => "n°\u{a0}",
        Lang::En => "no. ",
        Lang::Es | Lang::Pt => "n.º ",
        Lang::De => "Nr. ",
        Lang::It => "n. ",
    };
    format!(" {p}{}", e.numero)
}

/// Le courriel de relance, dans la langue du document : objet, rappel poli du
/// document (numéro, date d'envoi, montant), question simple, formule de politesse.
pub fn courriel(e: &Envoi, signataire: &str) -> Courriel {
    let r = reference(e);
    let date = Jour::depuis_iso(&e.envoye_le)
        .map(|j| j.en_lettres(e.langue))
        .unwrap_or_default();
    let montant = if e.montant.is_empty() {
        String::new()
    } else {
        crate::lang::with_lang(e.langue, || {
            crate::filters::apply(
                &e.montant,
                &[crate::parse::Filter {
                    name: "money".into(),
                    arg: None,
                }],
            )
        })
    };
    let (objet, corps) = match (e.langue, e.genre) {
        (Lang::Fr, Genre::Facture) => (
            format!("Relance : facture{r}"),
            format!(
                "Bonjour,\n\nSauf erreur de ma part, la facture{r} que je vous ai envoyée le {date}{m} reste à ce jour impayée. Il s'agit peut-être d'un simple oubli : pourriez-vous me confirmer la date de règlement prévue ?\n\nSi le paiement a été effectué entre-temps, merci de ne pas tenir compte de ce message.",
                m = si(&montant, |m| format!(", d'un montant de {m},"))
            ),
        ),
        (Lang::Fr, Genre::Devis) => (
            format!("Suite à notre devis{r}"),
            format!(
                "Bonjour,\n\nJe me permets de revenir vers vous au sujet du devis{r} que je vous ai adressé le {date}{m}. Avez-vous pu l'étudier ? Je reste à votre disposition pour en parler ou l'ajuster à vos besoins.",
                m = si(&montant, |m| format!(" ({m})"))
            ),
        ),
        (Lang::En, Genre::Facture) => (
            format!("Reminder: invoice{r}"),
            format!(
                "Hello,\n\nUnless I am mistaken, the invoice{r} I sent you on {date}{m} is still unpaid. It may simply have been overlooked: could you let me know when payment is planned?\n\nIf you have already paid, please disregard this message.",
                m = si(&montant, |m| format!(", for {m},"))
            ),
        ),
        (Lang::En, Genre::Devis) => (
            format!("Following up on our quote{r}"),
            format!(
                "Hello,\n\nI am following up on the quote{r} I sent you on {date}{m}. Have you had a chance to look at it? I would be happy to discuss it or adjust it to your needs.",
                m = si(&montant, |m| format!(" ({m})"))
            ),
        ),
        (Lang::Es, Genre::Facture) => (
            format!("Recordatorio: factura{r}"),
            format!(
                "Hola:\n\nSalvo error por mi parte, la factura{r} que le envié el {date}{m} sigue pendiente de pago. Quizás se trate de un simple olvido: ¿podría confirmarme la fecha de pago prevista?\n\nSi ya ha realizado el pago, no tenga en cuenta este mensaje.",
                m = si(&montant, |m| format!(", por un importe de {m},"))
            ),
        ),
        (Lang::Es, Genre::Devis) => (
            format!("Seguimiento de nuestro presupuesto{r}"),
            format!(
                "Hola:\n\nMe pongo en contacto con usted en relación con el presupuesto{r} que le envié el {date}{m}. ¿Ha podido revisarlo? Quedo a su disposición para comentarlo o adaptarlo a sus necesidades.",
                m = si(&montant, |m| format!(" ({m})"))
            ),
        ),
        (Lang::De, Genre::Facture) => (
            format!("Zahlungserinnerung: Rechnung{r}"),
            format!(
                "Guten Tag,\n\nsofern ich nichts übersehen habe, ist die Rechnung{r}, die ich Ihnen am {date} geschickt habe{m}, noch offen. Vielleicht ist sie nur untergegangen: Können Sie mir sagen, wann die Zahlung geplant ist?\n\nFalls Sie bereits bezahlt haben, betrachten Sie diese Nachricht bitte als gegenstandslos.",
                m = si(&montant, |m| format!(" (über {m})"))
            ),
        ),
        (Lang::De, Genre::Devis) => (
            format!("Nachfrage zu unserem Angebot{r}"),
            format!(
                "Guten Tag,\n\nich komme auf das Angebot{r} zurück, das ich Ihnen am {date} geschickt habe{m}. Hatten Sie Gelegenheit, es zu prüfen? Gern bespreche ich es mit Ihnen oder passe es an Ihre Wünsche an.",
                m = si(&montant, |m| format!(" ({m})"))
            ),
        ),
        (Lang::It, Genre::Facture) => (
            format!("Sollecito: fattura{r}"),
            format!(
                "Buongiorno,\n\nsalvo errori da parte mia, la fattura{r} che le ho inviato il {date}{m} risulta ancora da pagare. Forse si tratta di una semplice dimenticanza: potrebbe indicarmi la data di pagamento prevista?\n\nSe il pagamento è già stato effettuato, non tenga conto di questo messaggio.",
                m = si(&montant, |m| format!(", per un importo di {m},"))
            ),
        ),
        (Lang::It, Genre::Devis) => (
            format!("In merito al nostro preventivo{r}"),
            format!(
                "Buongiorno,\n\nmi permetto di ricontattarla in merito al preventivo{r} che le ho inviato il {date}{m}. Ha avuto modo di esaminarlo? Resto a disposizione per parlarne o adattarlo alle sue esigenze.",
                m = si(&montant, |m| format!(" ({m})"))
            ),
        ),
        (Lang::Pt, Genre::Facture) => (
            format!("Lembrete: fatura{r}"),
            format!(
                "Olá,\n\nSalvo erro da minha parte, a fatura{r} que lhe enviei a {date}{m} continua por pagar. Talvez se trate de um simples esquecimento: poderia confirmar-me a data prevista para o pagamento?\n\nCaso o pagamento já tenha sido efetuado, queira ignorar esta mensagem.",
                m = si(&montant, |m| format!(", no montante de {m},"))
            ),
        ),
        (Lang::Pt, Genre::Devis) => (
            format!("Seguimento do nosso orçamento{r}"),
            format!(
                "Olá,\n\nVenho por este meio retomar o contacto a propósito do orçamento{r} que lhe enviei a {date}{m}. Já teve oportunidade de o analisar? Fico ao dispor para falarmos sobre ele ou adaptá-lo às suas necessidades.",
                m = si(&montant, |m| format!(" ({m})"))
            ),
        ),
    };
    let salut = match e.langue {
        Lang::Fr => "Bien cordialement,",
        Lang::En => "Best regards,",
        Lang::Es => "Un cordial saludo,",
        Lang::De => "Mit freundlichen Grüßen",
        Lang::It => "Cordiali saluti,",
        Lang::Pt => "Com os melhores cumprimentos,",
    };
    let mut corps = format!("{corps}\n\n{salut}\n");
    let signataire = signataire.trim();
    if !signataire.is_empty() {
        corps.push_str(signataire);
        corps.push('\n');
    }
    Courriel {
        a: e.a.clone(),
        objet,
        corps,
    }
}

fn si(s: &str, f: impl Fn(&str) -> String) -> String {
    if s.is_empty() { String::new() } else { f(s) }
}

/// Synonymes, pour retrouver dans le document d'origine les champs de la lettre de
/// relance quand ils ne portent pas exactement le même nom.
const SYNONYMES: &[(&str, &[&str])] = &[
    (
        "entreprise",
        &[
            "entreprise",
            "societe",
            "société",
            "mon_entreprise",
            "ma_societe",
            "company",
            "my_company",
            "empresa",
            "firma",
            "azienda",
        ],
    ),
    (
        "adresse",
        &[
            "adresse",
            "mon_adresse",
            "adresse_expediteur",
            "address",
            "my_address",
            "dirección",
            "anschrift",
            "indirizzo",
            "morada",
        ],
    ),
    (
        "adresse_dest",
        &[
            "adresse_client",
            "adresse_destinataire",
            "client_address",
            "customer_address",
            "recipient_address",
            "dirección_cliente",
            "kundenadresse",
            "indirizzo_cliente",
            "morada_cliente",
        ],
    ),
    (
        "ville",
        &["ville", "city", "ciudad", "ort", "stadt", "città", "cidade"],
    ),
    (
        "nom",
        &[
            "nom",
            "mon_nom",
            "signataire",
            "name",
            "my_name",
            "nombre",
            "nome",
        ],
    ),
];

/// La lettre « Relance de facture » dans la langue du document, et ses réponses déjà
/// remplies : numéro, date et montant de la facture, client, échéance à huit jours,
/// et ce que le document d'origine sait de l'expéditeur (entreprise, adresse,
/// ville, nom). `None` pour un devis.
pub fn lettre(
    e: &Envoi,
    aujourdhui: Jour,
) -> Option<(crate::modele::Modele, BTreeMap<String, String>)> {
    if e.genre != Genre::Facture {
        return None;
    }
    let m = crate::lettres::lettre(crate::lettres::RELANCE_FACTURE, e.langue)?;
    let mut r = BTreeMap::new();
    let mut mettre = |cle: &str, v: String| {
        if let Some(nom) = crate::lettres::champ(cle, e.langue)
            && !v.trim().is_empty()
        {
            r.insert(nom.to_string(), v);
        }
    };
    mettre("facture", e.numero.clone());
    mettre("date_facture", e.date_document.clone());
    mettre("montant", e.montant.clone());
    mettre("destinataire", e.client.clone());
    mettre("date", aujourdhui.iso());
    mettre("echeance", aujourdhui.plus(8).iso());
    for (cle, synonymes) in SYNONYMES {
        // Le nom exact dans la langue de la lettre d'abord, puis les synonymes.
        let exact = crate::lettres::champ(cle, e.langue);
        let v = exact
            .and_then(|n| e.valeurs.get(n))
            .or_else(|| synonymes.iter().find_map(|s| e.valeurs.get(*s)))
            .cloned()
            .unwrap_or_default();
        mettre(cle, v);
    }
    Some((m, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vals(paires: &[(&str, &str)]) -> Values {
        let mut v = Values::default();
        for (k, x) in paires {
            v.set(*k, *x);
        }
        v
    }

    fn jour(s: &str) -> Jour {
        Jour::depuis_iso(s).unwrap()
    }

    #[test]
    fn calendrier() {
        assert_eq!(jour("1970-01-01"), Jour(0));
        assert_eq!(jour("2026-12-14").iso(), "2026-12-14");
        assert_eq!(jour("2026-12-20").plus(15).iso(), "2027-01-04");
        assert_eq!(jour("2028-02-28").plus(1).iso(), "2028-02-29");
        assert_eq!(jour("1969-12-31"), Jour(-1));
        assert!(Jour::depuis_iso("2026-02-30").is_none());
        assert!(Jour::depuis_iso("demain").is_none());
        assert_eq!(jour("2026-11-28").en_lettres(Lang::Fr), "28 novembre 2026");
        assert!(Jour::aujourdhui() > jour("2026-01-01"));
    }

    #[test]
    fn reconnait_factures_et_devis_en_six_langues() {
        let v = Values::default();
        for (titre, g) in [
            ("Facture n° 2026-014", Some(Genre::Facture)),
            ("Invoice #12", Some(Genre::Facture)),
            ("Factura 7", Some(Genre::Facture)),
            ("Rechnung Nr. 45", Some(Genre::Facture)),
            ("Fattura n. 9", Some(Genre::Facture)),
            ("Fatura n.º 3", Some(Genre::Facture)),
            ("Devis n°3", Some(Genre::Devis)),
            ("Quote for website", Some(Genre::Devis)),
            ("Presupuesto", Some(Genre::Devis)),
            ("Angebot 2026", Some(Genre::Devis)),
            ("Preventivo", Some(Genre::Devis)),
            ("Orçamento", Some(Genre::Devis)),
            ("Devis valant facture", Some(Genre::Devis)),
            ("Relance de facture", None),
            ("Zahlungserinnerung", None),
            ("Compte rendu de réunion", None),
            ("Modèle de facture", Some(Genre::Facture)),
        ] {
            assert_eq!(genre(titre, "", &v), g, "{titre}");
        }
        // Le titre ne dit rien : le début du texte, puis les champs.
        assert_eq!(
            genre(
                "Atelier Dupuis",
                "ATELIER DUPUIS\n\nFACTURE N° 12\n\nDésignation…",
                &v
            ),
            Some(Genre::Facture)
        );
        assert_eq!(
            genre("Sans titre", "Bonjour", &vals(&[("numero_devis", "3")])),
            Some(Genre::Devis)
        );
        // Un champ vide ne compte pas.
        assert_eq!(
            genre("Sans titre", "Bonjour", &vals(&[("numero_devis", "")])),
            None
        );
    }

    #[test]
    fn trouve_le_numero() {
        let v = Values::default();
        assert_eq!(
            numero("Facture n° 2026-014", "", &v, Genre::Facture),
            "2026-014"
        );
        assert_eq!(numero("Devis n°3", "", &v, Genre::Devis), "3");
        assert_eq!(numero("Invoice #A-12", "", &v, Genre::Facture), "A-12");
        assert_eq!(numero("Rechnung Nr. 45", "", &v, Genre::Facture), "45");
        assert_eq!(numero("Fatura n.º 3", "", &v, Genre::Facture), "3");
        assert_eq!(numero("Invoice 2026/7.", "", &v, Genre::Facture), "2026/7");
        assert_eq!(numero("Facture", "", &v, Genre::Facture), "");
        assert_eq!(numero("Facture pour Marc", "", &v, Genre::Facture), "");
        assert_eq!(numero("Facture 12/11/2026", "", &v, Genre::Facture), "");
        assert_eq!(
            numero(
                "Facture",
                "Facture N° : F-88\nClient : Marc",
                &v,
                Genre::Facture
            ),
            "F-88"
        );
        // Un champ l'emporte sur le texte, et le plus précis d'abord.
        let v = vals(&[("numero", "1"), ("numero_facture", "F-2"), ("tel", "0601")]);
        assert_eq!(numero("Facture n° 9", "", &v, Genre::Facture), "F-2");
        let v = vals(&[("numero", "7")]);
        assert_eq!(numero("Facture", "", &v, Genre::Facture), "7");
        let mut v = vals(&[("date_facture", "2026-11-28")]);
        v.types.insert("date_facture".into(), VarType::Date);
        assert_eq!(numero("Facture", "", &v, Genre::Facture), "");
    }

    #[test]
    fn lit_le_total_dans_le_texte() {
        let t = "Désignation | Prix\nConception | 450,00 €\nTotal HT : 1 470,00 €\nTVA 20 % : 294,00 €\nTotal TTC : 1\u{202f}764,00\u{a0}€\n";
        assert_eq!(total_du_texte(t).as_deref(), Some("1764.00"));
        assert_eq!(
            total_du_texte("Amount due: $1,764.50").as_deref(),
            Some("1764.50")
        );
        assert_eq!(
            total_du_texte("Gesamtbetrag: 1.764,00 EUR").as_deref(),
            Some("1764.00")
        );
        assert_eq!(total_du_texte("Total : 300 €").as_deref(), Some("300"));
        assert_eq!(total_du_texte("Total HT : 300 €"), None);
        assert_eq!(total_du_texte("Bonjour"), None);
        assert_eq!(nombre_normalise("1,234,567"), Some("1234567".into()));
        assert_eq!(nombre_normalise("€"), None);
        // Le total calculé l'emporte sur un prix unitaire, pas sur un champ « total ».
        let mut v = vals(&[("prix_1", "450")]);
        v.types.insert("prix_1".into(), VarType::Money);
        assert_eq!(montant(&v, t), "1764.00");
        assert_eq!(montant(&v, "Bonjour"), "450");
        let v = vals(&[("total_ttc", "1800")]);
        assert_eq!(montant(&v, t), "1800");
    }

    #[test]
    fn trouve_le_client() {
        let v = vals(&[
            ("nom", "Marie Expéditrice"),
            ("client", "Atelier Dupuis"),
            ("nom_client", "Marc"),
            ("adresse_client", "3 rue des Lilas"),
        ]);
        assert_eq!(client(&v, ""), "Marc");
        let v = vals(&[("client", "Atelier Dupuis\n3 rue des Lilas")]);
        assert_eq!(client(&v, ""), "Atelier Dupuis");
        let v = vals(&[("email_client", "marc@x.fr")]);
        assert_eq!(client(&v, "marc.dupont@exemple.fr"), "Marc Dupont");
        assert_eq!(client(&v, "contact@atelier.fr"), "contact@atelier.fr");
        assert_eq!(client(&Values::default(), "j2@x.fr"), "j2@x.fr");
    }

    #[test]
    fn suit_une_facture_et_propose_la_relance_quinze_jours_apres() {
        let mut v = vals(&[
            ("numero_facture", "F-2026-014"),
            ("client", "Marc"),
            ("email_client", "marc@exemple.fr"),
            ("date_facture", "2026-11-20"),
            ("total_ht", "1000"),
            ("total_ttc", "1200"),
            ("vide", " "),
        ]);
        v.types.insert("date_facture".into(), VarType::Date);
        let aujourdhui = jour("2026-11-28");
        let e = suivre(
            "Facture",
            "",
            &v,
            Lang::Fr,
            " marc@exemple.fr ",
            "/docs/facture.varium.json",
            aujourdhui,
        )
        .unwrap();
        assert_eq!(e.genre, Genre::Facture);
        assert_eq!(e.numero, "F-2026-014");
        assert_eq!(e.client, "Marc");
        assert_eq!(e.a, "marc@exemple.fr");
        assert_eq!(e.montant, "1200");
        assert_eq!(e.date_document, "2026-11-20");
        assert_eq!(e.envoye_le, "2026-11-28");
        assert_eq!(e.rappel_le, "2026-12-13");
        assert!(!e.valeurs.contains_key("vide"));
        assert!(!e.a_relancer(jour("2026-12-12")));
        assert!(e.a_relancer(jour("2026-12-13")));
        assert_eq!(e.jours_depuis_envoi(jour("2026-12-13")), 15);
        // Un document ordinaire n'est pas suivi.
        assert!(
            suivre(
                "Lettre",
                "Bonjour",
                &Values::default(),
                Lang::Fr,
                "",
                "",
                aujourdhui
            )
            .is_none()
        );
    }

    #[test]
    fn liste_des_envois() {
        let j = jour("2026-12-01");
        let e = |n: &str, rappel: &str| Envoi {
            numero: n.into(),
            a: "marc@x.fr".into(),
            rappel_le: rappel.into(),
            ..Envoi::default()
        };
        let mut l = Vec::new();
        ajouter(&mut l, e("1", "2026-11-30"));
        ajouter(&mut l, e("2", "2026-11-20"));
        ajouter(&mut l, e("3", "2026-12-05"));
        assert_eq!(a_relancer(&l, j), vec![1, 0]);
        // Renvoyer la facture 1 la remplace (et repousse son rappel).
        ajouter(&mut l, e("1", "2026-12-16"));
        assert_eq!(l.len(), 3);
        assert_eq!(a_relancer(&l, j), vec![0]);
        // Relancée, puis reportée, puis close.
        l[0].relancee(j);
        assert_eq!(l[0].relances, 1);
        assert_eq!(l[0].rappel_le, "2026-12-16");
        l[1].reporter(j, 7);
        assert_eq!(l[1].rappel_le, "2026-12-08");
        l[2].clos = true;
        assert!(a_relancer(&l, jour("2027-01-01")).len() == 2);
        // La liste reste bornée, les envois clos partent d'abord.
        for i in 0..250 {
            ajouter(&mut l, e(&format!("x{i}"), "2027-01-01"));
        }
        assert_eq!(l.len(), MAX_ENVOIS);
        assert!(l.iter().all(|x| !x.clos));
    }

    #[test]
    fn courriel_de_relance_dans_six_langues() {
        for l in Lang::ALL {
            for g in [Genre::Facture, Genre::Devis] {
                let e = Envoi {
                    genre: g,
                    numero: "3".into(),
                    a: "marc@x.fr".into(),
                    montant: "1200".into(),
                    envoye_le: "2026-11-28".into(),
                    langue: l,
                    ..Envoi::default()
                };
                let c = courriel(&e, "Marie Martin");
                assert_eq!(c.a, "marc@x.fr");
                assert!(c.objet.ends_with('3'), "{}", c.objet);
                assert!(
                    c.corps.contains("2026") && c.corps.contains("1"),
                    "{}",
                    c.corps
                );
                assert!(c.corps.contains("200"), "{l:?} {g:?} : {}", c.corps);
                assert!(c.corps.trim_end().ends_with("Marie Martin"));
                assert!(!c.corps.contains("  ") && !c.corps.contains(" ,"));
                // Sans numéro ni montant, les phrases restent correctes.
                let e = Envoi {
                    numero: String::new(),
                    montant: String::new(),
                    ..e
                };
                let c = courriel(&e, "");
                assert!(!c.objet.ends_with(' ') && !c.objet.contains("  "));
                assert!(
                    !c.corps.contains("  ") && !c.corps.contains(" ,"),
                    "{}",
                    c.corps
                );
                assert!(!c.corps.contains("()"));
            }
        }
        let e = Envoi {
            numero: "F-9".into(),
            envoye_le: "2026-11-28".into(),
            montant: "1200".into(),
            ..Envoi::default()
        };
        let c = courriel(&e, "");
        assert_eq!(c.objet, "Relance : facture n°\u{a0}F-9");
        assert!(
            c.corps
                .contains("envoyée le 28 novembre 2026, d'un montant de"),
            "{}",
            c.corps
        );
    }

    #[test]
    fn lettre_de_relance_remplie() {
        for l in Lang::ALL {
            let e = Envoi {
                genre: Genre::Facture,
                numero: "F-9".into(),
                client: "Atelier Dupuis".into(),
                montant: "1200".into(),
                date_document: "2026-11-20".into(),
                langue: l,
                valeurs: [
                    ("societe", "Martin & fils"),
                    ("ville", "Lyon"),
                    ("signataire", "Marie Martin"),
                ]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
                ..Envoi::default()
            };
            let (m, r) = lettre(&e, jour("2026-12-14")).unwrap();
            let champ = |c: &str| r.get(crate::lettres::champ(c, l).unwrap()).cloned();
            assert_eq!(champ("facture").as_deref(), Some("F-9"));
            assert_eq!(champ("montant").as_deref(), Some("1200"));
            assert_eq!(champ("destinataire").as_deref(), Some("Atelier Dupuis"));
            assert_eq!(champ("date_facture").as_deref(), Some("2026-11-20"));
            assert_eq!(champ("echeance").as_deref(), Some("2026-12-22"));
            assert_eq!(champ("entreprise").as_deref(), Some("Martin & fils"));
            assert_eq!(champ("nom").as_deref(), Some("Marie Martin"));
            // Ville : nom exact en français, synonyme ailleurs (« city »…).
            assert_eq!(champ("ville").as_deref(), Some("Lyon"));
            // Toutes les réponses sont des champs de la lettre.
            for k in r.keys() {
                assert!(m.questions.iter().any(|q| &q.champ == k), "{k} ({l:?})");
            }
        }
        let devis = Envoi {
            genre: Genre::Devis,
            ..Envoi::default()
        };
        assert!(lettre(&devis, Jour(0)).is_none());
    }

    #[test]
    fn anciens_reglages_lisibles() {
        // Un envoi enregistré avec moins de champs (ou des champs inconnus) se relit.
        let e: Envoi = serde_json::from_str(
            r#"{"genre":"devis","numero":"3","a":"marc@x.fr","rappel_le":"2026-12-01","inconnu":1}"#,
        )
        .unwrap();
        assert_eq!(e.genre, Genre::Devis);
        assert_eq!(e.langue, Lang::Fr);
        assert!(e.a_relancer(jour("2026-12-01")));
        let l: Vec<Envoi> = serde_json::from_str("[]").unwrap();
        assert!(l.is_empty());
        let rond: Envoi = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(rond, e);
    }
}
