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

/// Nombre de dates de relance retenues par envoi.
const MAX_DATES_RELANCE: usize = 6;

/// Délai, en jours, laissé au client dans un courriel ou une lettre de relance.
pub const DELAI_REGLEMENT: i64 = 8;

/// Le ton de la relance : la relance graduée monte d'un cran à chaque relance restée
/// sans effet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ton {
    /// Première relance : « peut-être un simple oubli ».
    Courtois,
    /// Deuxième relance : date limite et, pour une facture, rappel des pénalités de
    /// retard et de l'indemnité forfaitaire de recouvrement.
    Ferme,
    /// Troisième relance et suivantes : dernier rappel avant mise en demeure (facture)
    /// ou dernier message avant de classer le devis.
    DernierAvis,
}

impl Ton {
    pub const TOUS: [Ton; 3] = [Ton::Courtois, Ton::Ferme, Ton::DernierAvis];
}

/// Le ton proposé pour la prochaine relance de `e` : courtois, puis ferme, puis dernier
/// avis.
pub fn ton(e: &Envoi) -> Ton {
    match e.relances {
        0 => Ton::Courtois,
        1 => Ton::Ferme,
        _ => Ton::DernierAvis,
    }
}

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

/// Nombre de règlements partiels gardés par facture (au-delà, les deux plus anciens
/// sont fondus en un seul : le total reçu reste exact).
const MAX_PAIEMENTS: usize = 24;

/// Un règlement reçu pour une facture : acompte, règlement partiel, ou dernier
/// virement d'une facture soldée avec un écart accepté (« Le virement qui ne tombe
/// pas juste »).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Paiement {
    /// Date de réception (ISO).
    pub le: String,
    /// Montant reçu.
    pub montant: f64,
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
    /// Dates des relances faites (ISO), de la plus ancienne à la plus récente ; vide
    /// pour un envoi suivi avant la relance graduée.
    pub relances_le: Vec<String>,
    /// Réglée, acceptée ou abandonnée : plus de rappel.
    pub clos: bool,
    /// Date du règlement (ou de la réponse au devis), ISO ; vide si l'affaire n'est
    /// pas close ou l'a été avant « Le bon moment pour relancer ».
    pub regle_le: String,
    /// Les règlements reçus, du plus ancien au plus récent ; vide pour une facture
    /// réglée d'un coup (ou suivie avant « Le virement qui ne tombe pas juste »).
    pub paiements: Vec<Paiement>,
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
        self.relances_le.push(aujourdhui.iso());
        if self.relances_le.len() > MAX_DATES_RELANCE {
            self.relances_le.remove(0);
        }
        self.rappel_le = aujourdhui.plus(DELAI).iso();
    }

    /// La facture est réglée (le devis a reçu sa réponse) aujourd'hui : plus de rappel,
    /// et la date sert à apprendre les habitudes du client.
    pub fn regler(&mut self, aujourdhui: Jour) {
        // Après des règlements partiels, le dernier virement est celui du reste dû.
        if !self.clos
            && !self.paiements.is_empty()
            && let Some(r) = self.reste_du().filter(|r| *r >= 0.005)
        {
            self.paiements.push(Paiement {
                le: aujourdhui.iso(),
                montant: r,
            });
        }
        self.fermer(aujourdhui);
    }

    /// Close l'affaire le `jour`, sans toucher aux règlements.
    fn fermer(&mut self, jour: Jour) {
        self.clos = true;
        self.regle_le = jour.iso();
    }

    /// La facture a été réglée le `jour` (« Réglée quand ? » : hier, la semaine
    /// dernière…) ; la date est ramenée entre l'envoi et aujourd'hui.
    pub fn regler_le(&mut self, jour: Jour, aujourdhui: Jour) {
        let mut j = jour.min(aujourdhui);
        if let Some(envoi) = Jour::depuis_iso(&self.envoye_le) {
            j = j.max(envoi.min(aujourdhui));
        }
        self.regler(j);
    }

    /// Montant de la facture, s'il est connu.
    pub fn montant_connu(&self) -> Option<f64> {
        crate::filters::parse_number(&self.montant).filter(|m| m.is_finite())
    }

    /// Total déjà reçu en règlements partiels.
    pub fn deja_recu(&self) -> f64 {
        centime(
            self.paiements
                .iter()
                .map(|p| p.montant)
                .filter(|m| m.is_finite())
                .sum(),
        )
    }

    /// Ce qui reste à payer sur la facture (montant moins les règlements partiels,
    /// jamais négatif) ; `None` si le montant n'est pas connu.
    pub fn reste_du(&self) -> Option<f64> {
        self.montant_connu()
            .map(|m| centime((m - self.deja_recu()).max(0.0)))
    }

    /// L'écart accepté à la clôture (frais bancaires, escompte) : ce qui manquait
    /// quand la facture a été marquée réglée après des règlements partiels.
    pub fn ecart_accepte(&self) -> Option<f64> {
        if !self.clos || self.paiements.is_empty() {
            return None;
        }
        self.reste_du().filter(|r| *r >= 0.005)
    }

    /// « Le virement qui ne tombe pas juste » : `montant` reçu le `jour` (ramené entre
    /// l'envoi et aujourd'hui). Si la facture est soldée — ou si l'on accepte l'écart
    /// (`solder`) —, elle est marquée réglée à cette date ; sinon elle reste suivie
    /// pour le reste dû, avec un rappel dans `DELAI` jours. Un montant nul ou invalide
    /// ne change rien.
    pub fn encaisser(&mut self, montant: f64, jour: Jour, aujourdhui: Jour, solder: bool) {
        if !montant.is_finite() || montant <= 0.0 {
            return;
        }
        let mut j = jour.min(aujourdhui);
        if let Some(envoi) = Jour::depuis_iso(&self.envoye_le) {
            j = j.max(envoi.min(aujourdhui));
        }
        self.paiements.push(Paiement {
            le: j.iso(),
            montant: centime(montant),
        });
        while self.paiements.len() > MAX_PAIEMENTS {
            let premier = self.paiements.remove(0);
            self.paiements[0].montant = centime(self.paiements[0].montant + premier.montant);
        }
        if solder || self.reste_du().is_none_or(|r| r < 0.005) {
            self.fermer(j);
        } else {
            self.reporter(aujourdhui, DELAI);
        }
    }

    /// Suivre à nouveau une affaire close : prochain rappel dans `DELAI` jours.
    pub fn rouvrir(&mut self, aujourdhui: Jour) {
        self.clos = false;
        self.regle_le.clear();
        // Le virement qui avait soldé la facture n'a pas suffi : on le retire, les
        // acomptes d'avant restent comptés.
        if !self.paiements.is_empty() && self.reste_du().is_some_and(|r| r < 0.005) {
            self.paiements.pop();
        }
        self.reporter(aujourdhui, DELAI);
    }

    /// Jours entre l'envoi et le règlement, si l'affaire est close avec une date
    /// plausible (pas avant l'envoi, moins d'un an après).
    pub fn delai_de_reglement(&self) -> Option<i64> {
        if !self.clos {
            return None;
        }
        let d = Jour::depuis_iso(&self.regle_le)?.0 - Jour::depuis_iso(&self.envoye_le)?.0;
        (0..=MAX_DELAI_APPRIS).contains(&d).then_some(d)
    }

    /// Même client (même adresse, sinon même nom) ?
    pub(crate) fn meme_client(&self, autre: &Envoi) -> bool {
        let a = self.a.trim();
        let b = autre.a.trim();
        if !a.is_empty() && !b.is_empty() {
            return a.eq_ignore_ascii_case(b);
        }
        let n = self.client.trim();
        !n.is_empty() && n.to_lowercase() == autre.client.trim().to_lowercase()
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

/// Arrondi au centime.
pub(crate) fn centime(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

/// Ajoute un envoi au suivi : un renvoi de la même facture (même destinataire, même
/// numéro) remplace l'ancien et repart pour quinze jours — ou pour le délai habituel
/// du client, s'il est connu (« Le bon moment pour relancer ») ; la liste reste bornée.
pub fn ajouter(envois: &mut Vec<Envoi>, mut e: Envoi) {
    // Un renvoi de la facture garde les règlements partiels déjà reçus.
    if e.paiements.is_empty()
        && let Some(ancien) = envois.iter().find(|x| !x.clos && x.meme_affaire(&e))
    {
        e.paiements = ancien.paiements.clone();
    }
    envois.retain(|x| !x.meme_affaire(&e));
    if !e.clos
        && e.relances == 0
        && let Some(h) = habitude(envois, &e)
        && let Some(envoi) = Jour::depuis_iso(&e.envoye_le)
    {
        e.rappel_le = envoi.plus(h.premier_rappel()).iso();
    }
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
// Le bon moment pour relancer : les habitudes de chaque client
// ---------------------------------------------------------------------------------

/// Délai de règlement le plus long retenu pour apprendre (au-delà : erreur de saisie
/// ou affaire exceptionnelle).
const MAX_DELAI_APPRIS: i64 = 365;

/// Nombre de règlements passés nécessaires pour parler d'habitude.
pub const REGLEMENTS_MIN: usize = 2;

/// Nombre de règlements récents pris en compte.
const REGLEMENTS_RETENUS: usize = 6;

/// Marge laissée après le délai habituel avant de proposer la relance.
pub const MARGE_HABITUDE: i64 = 3;

/// Premier rappel au plus tôt et au plus tard, quel que soit le client.
const PREMIER_RAPPEL_MIN: i64 = 7;
const PREMIER_RAPPEL_MAX: i64 = 75;

/// Comment un client règle d'habitude ses factures (ou répond à ses devis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Habitude {
    /// Délai habituel (médiane), en jours depuis l'envoi.
    pub jours: i64,
    /// Nombre de règlements passés sur lesquels il repose.
    pub reglements: usize,
}

impl Habitude {
    /// Jours entre l'envoi et le premier rappel : le délai habituel plus une petite
    /// marge, borné entre une semaine et deux mois et demi.
    pub fn premier_rappel(self) -> i64 {
        (self.jours + MARGE_HABITUDE).clamp(PREMIER_RAPPEL_MIN, PREMIER_RAPPEL_MAX)
    }

    /// Jours de retard habituels par rapport aux quinze jours ordinaires (négatif : le
    /// client règle en avance).
    pub fn retard(self) -> i64 {
        self.jours - DELAI
    }
}

/// L'habitude du client de `e` pour ce genre d'envoi (factures ou devis), d'après ses
/// derniers règlements datés ; `None` sans assez d'historique. L'envoi `e` lui-même
/// (ou un renvoi du même document) n'entre pas dans le calcul.
pub fn habitude(envois: &[Envoi], e: &Envoi) -> Option<Habitude> {
    let passes = delais_passes(envois, e);
    if passes.len() < REGLEMENTS_MIN {
        return None;
    }
    // Les plus récents seulement : un client peut changer ses habitudes.
    let mut d = passes[passes.len().saturating_sub(REGLEMENTS_RETENUS)..].to_vec();
    d.sort_unstable();
    let n = d.len();
    let jours = if n % 2 == 1 {
        d[n / 2]
    } else {
        (d[n / 2 - 1] + d[n / 2] + 1) / 2
    };
    Some(Habitude {
        jours,
        reglements: n,
    })
}

/// Les délais de règlement passés du client de `e` (même genre), du plus ancien au
/// plus récent règlement.
fn delais_passes(envois: &[Envoi], e: &Envoi) -> Vec<i64> {
    let mut passes: Vec<(Jour, i64)> = envois
        .iter()
        .filter(|x| x.genre == e.genre && x.meme_client(e) && !x.meme_affaire(e))
        .filter_map(|x| Some((Jour::depuis_iso(&x.regle_le)?, x.delai_de_reglement()?)))
        .collect();
    passes.sort_by_key(|p| p.0);
    passes.into_iter().map(|p| p.1).collect()
}

/// « Le client qui ralentit » : un envoi en attente depuis nettement plus longtemps
/// que le délai habituel de son client (au moins le double, et une semaine de plus).
/// Un client d'habitude ponctuel qui tarde annonce souvent une difficulté : mieux vaut
/// le savoir tôt.
pub fn retard_inhabituel(envois: &[Envoi], e: &Envoi, aujourdhui: Jour) -> Option<Habitude> {
    if e.clos {
        return None;
    }
    let h = habitude(envois, e)?;
    let attente = e.jours_depuis_envoi(aujourdhui);
    (attente >= (2 * h.jours).max(h.jours + 7)).then_some(h)
}

/// Les trois derniers délais de règlement du client s'ils s'allongent nettement
/// (chacun plus long que le précédent, le dernier au moins une fois et demie le
/// premier et une semaine de plus) : « 10 → 18 → 27 jours ».
pub fn ralentit(envois: &[Envoi], e: &Envoi) -> Option<[i64; 3]> {
    s_allonge(&delais_passes(envois, e))
}

/// Les trois derniers délais de `d` (du plus ancien au plus récent règlement) s'ils
/// s'allongent nettement : voir [`ralentit`].
pub(crate) fn s_allonge(d: &[i64]) -> Option<[i64; 3]> {
    let [a, b, c] = *d.get(d.len().checked_sub(3)?..)? else {
        return None;
    };
    (a < b && b < c && 2 * c >= 3 * a && c - a >= 7).then_some([a, b, c])
}

/// Un envoi resté sans règlement au-delà des quinze jours ordinaires, mais dont le
/// client règle d'habitude plus tard : « pas d'inquiétude avant le … ». Rend les
/// indices, l'habitude et le jour du rappel, du plus proche au plus lointain.
pub fn sans_inquietude(envois: &[Envoi], aujourdhui: Jour) -> Vec<(usize, Habitude, Jour)> {
    let mut v: Vec<(usize, Habitude, Jour)> = envois
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.clos && e.relances == 0 && e.jours_depuis_envoi(aujourdhui) >= DELAI)
        .filter_map(|(i, e)| {
            let rappel = Jour::depuis_iso(&e.rappel_le)?;
            if rappel <= aujourdhui {
                return None;
            }
            let h = habitude(envois, e)?;
            (h.retard() > 0).then_some((i, h, rappel))
        })
        .collect();
    v.sort_by_key(|x| x.2);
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
        relances_le: Vec::new(),
        clos: false,
        regle_le: String::new(),
        paiements: Vec::new(),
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

/// Le courriel de relance, dans la langue du document et sur le ton `ton` : objet,
/// rappel du document (numéro, date d'envoi, montant), puis selon le ton une question
/// polie, une date limite (avec les pénalités de retard pour une facture) ou le dernier
/// avis avant mise en demeure ; formule de politesse et signataire.
pub fn courriel(e: &Envoi, ton: Ton, signataire: &str, aujourdhui: Jour) -> Courriel {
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
    let echeance = aujourdhui.plus(DELAI_REGLEMENT).en_lettres(e.langue);
    let dates: Vec<String> = e
        .relances_le
        .iter()
        .filter_map(|d| Jour::depuis_iso(d))
        .map(|j| j.en_lettres(e.langue))
        .collect();
    let t = Textes {
        e,
        r: &r,
        date: &date,
        montant: &montant,
        echeance: &echeance,
        derniere: dates.last().map(String::as_str).unwrap_or(""),
        toutes: &dates.join(", "),
    };
    let (objet, mut corps) = match ton {
        Ton::Ferme => t.ferme(),
        Ton::DernierAvis => t.dernier_avis(),
        Ton::Courtois => t.courtois(),
    };
    // Le virement qui ne tombe pas juste : le reste exact, juste après le rappel de la
    // facture.
    if let Some(phrase) = phrase_partielle(e) {
        let morceaux: Vec<&str> = corps.splitn(3, "\n\n").collect();
        corps = match morceaux.as_slice() {
            [a, b, c] => format!("{a}\n\n{b}\n\n{phrase}\n\n{c}"),
            _ => format!("{corps}\n\n{phrase}"),
        };
    }
    let salut = salut(e.langue);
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

/// « Je vous remercie pour votre règlement partiel (500,00 € reçus au 3 décembre
/// 2026) : il reste 700,00 € à régler sur cette facture. » — dans la langue du
/// document, pour une facture en attente qui a déjà reçu des règlements partiels.
pub fn phrase_partielle(e: &Envoi) -> Option<String> {
    if e.genre != Genre::Facture || e.clos || e.paiements.is_empty() {
        return None;
    }
    let reste = e.reste_du().filter(|r| *r >= 0.005)?;
    let l = e.langue;
    let argent = |n: f64| crate::lang::with_lang(l, || crate::filters::format_money(n, "EUR"));
    let (recu, reste) = (argent(e.deja_recu()), argent(reste));
    let date = e
        .paiements
        .iter()
        .filter_map(|p| Jour::depuis_iso(&p.le))
        .max()
        .map(|j| j.en_lettres(l))
        .unwrap_or_default();
    Some(match l {
        Lang::Fr => format!(
            "Je vous remercie pour votre règlement partiel ({recu} reçus au {date}) : il reste {reste} à régler sur cette facture."
        ),
        Lang::En => format!(
            "Thank you for your partial payment ({recu} received as of {date}): {reste} remains due on this invoice."
        ),
        Lang::Es => format!(
            "Le agradezco su pago parcial ({recu} recibidos a fecha de {date}): quedan {reste} pendientes de pago en esta factura."
        ),
        Lang::De => format!(
            "Vielen Dank für Ihre Teilzahlung ({recu} erhalten, Stand {date}): Auf diese Rechnung sind noch {reste} offen."
        ),
        Lang::It => format!(
            "La ringrazio per il pagamento parziale ({recu} ricevuti al {date}): su questa fattura restano da saldare {reste}."
        ),
        Lang::Pt => format!(
            "Agradeço o seu pagamento parcial ({recu} recebidos até {date}): falta pagar {reste} desta fatura."
        ),
    })
}

/// La formule de politesse des courriels de relance, dans la langue du document.
pub(crate) fn salut(l: Lang) -> &'static str {
    match l {
        Lang::Fr => "Bien cordialement,",
        Lang::En => "Best regards,",
        Lang::Es => "Un cordial saludo,",
        Lang::De => "Mit freundlichen Grüßen",
        Lang::It => "Cordiali saluti,",
        Lang::Pt => "Com os melhores cumprimentos,",
    }
}

/// Les éléments communs aux courriels de relance, déjà mis en forme dans la langue du
/// document.
struct Textes<'a> {
    e: &'a Envoi,
    /// « n° 3 » (avec l'espace devant), vide sans numéro.
    r: &'a str,
    /// Date de l'envoi, en toutes lettres.
    date: &'a str,
    /// Montant mis en forme, vide sans montant.
    montant: &'a str,
    /// Date limite laissée au client, en toutes lettres.
    echeance: &'a str,
    /// Date de la dernière relance, vide si elle n'est pas connue.
    derniere: &'a str,
    /// Dates des relances précédentes, séparées par des virgules.
    toutes: &'a str,
}

impl Textes<'_> {
    /// Première relance : « peut-être un simple oubli ».
    fn courtois(&self) -> (String, String) {
        let (r, date, montant) = (self.r, self.date, self.montant);
        match (self.e.langue, self.e.genre) {
            (Lang::Fr, Genre::Facture) => (
                format!("Relance : facture{r}"),
                format!(
                    "Bonjour,\n\nSauf erreur de ma part, la facture{r} que je vous ai envoyée le {date}{m} reste à ce jour impayée. Il s'agit peut-être d'un simple oubli : pourriez-vous me confirmer la date de règlement prévue ?\n\nSi le paiement a été effectué entre-temps, merci de ne pas tenir compte de ce message.",
                    m = si(montant, |m| format!(", d'un montant de {m},"))
                ),
            ),
            (Lang::Fr, Genre::Devis) => (
                format!("Suite à notre devis{r}"),
                format!(
                    "Bonjour,\n\nJe me permets de revenir vers vous au sujet du devis{r} que je vous ai adressé le {date}{m}. Avez-vous pu l'étudier ? Je reste à votre disposition pour en parler ou l'ajuster à vos besoins.",
                    m = si(montant, |m| format!(" ({m})"))
                ),
            ),
            (Lang::En, Genre::Facture) => (
                format!("Reminder: invoice{r}"),
                format!(
                    "Hello,\n\nUnless I am mistaken, the invoice{r} I sent you on {date}{m} is still unpaid. It may simply have been overlooked: could you let me know when payment is planned?\n\nIf you have already paid, please disregard this message.",
                    m = si(montant, |m| format!(", for {m},"))
                ),
            ),
            (Lang::En, Genre::Devis) => (
                format!("Following up on our quote{r}"),
                format!(
                    "Hello,\n\nI am following up on the quote{r} I sent you on {date}{m}. Have you had a chance to look at it? I would be happy to discuss it or adjust it to your needs.",
                    m = si(montant, |m| format!(" ({m})"))
                ),
            ),
            (Lang::Es, Genre::Facture) => (
                format!("Recordatorio: factura{r}"),
                format!(
                    "Hola:\n\nSalvo error por mi parte, la factura{r} que le envié el {date}{m} sigue pendiente de pago. Quizás se trate de un simple olvido: ¿podría confirmarme la fecha de pago prevista?\n\nSi ya ha realizado el pago, no tenga en cuenta este mensaje.",
                    m = si(montant, |m| format!(", por un importe de {m},"))
                ),
            ),
            (Lang::Es, Genre::Devis) => (
                format!("Seguimiento de nuestro presupuesto{r}"),
                format!(
                    "Hola:\n\nMe pongo en contacto con usted en relación con el presupuesto{r} que le envié el {date}{m}. ¿Ha podido revisarlo? Quedo a su disposición para comentarlo o adaptarlo a sus necesidades.",
                    m = si(montant, |m| format!(" ({m})"))
                ),
            ),
            (Lang::De, Genre::Facture) => (
                format!("Zahlungserinnerung: Rechnung{r}"),
                format!(
                    "Guten Tag,\n\nsofern ich nichts übersehen habe, ist die Rechnung{r}, die ich Ihnen am {date} geschickt habe{m}, noch offen. Vielleicht ist sie nur untergegangen: Können Sie mir sagen, wann die Zahlung geplant ist?\n\nFalls Sie bereits bezahlt haben, betrachten Sie diese Nachricht bitte als gegenstandslos.",
                    m = si(montant, |m| format!(" (über {m})"))
                ),
            ),
            (Lang::De, Genre::Devis) => (
                format!("Nachfrage zu unserem Angebot{r}"),
                format!(
                    "Guten Tag,\n\nich komme auf das Angebot{r} zurück, das ich Ihnen am {date} geschickt habe{m}. Hatten Sie Gelegenheit, es zu prüfen? Gern bespreche ich es mit Ihnen oder passe es an Ihre Wünsche an.",
                    m = si(montant, |m| format!(" ({m})"))
                ),
            ),
            (Lang::It, Genre::Facture) => (
                format!("Sollecito: fattura{r}"),
                format!(
                    "Buongiorno,\n\nsalvo errori da parte mia, la fattura{r} che le ho inviato il {date}{m} risulta ancora da pagare. Forse si tratta di una semplice dimenticanza: potrebbe indicarmi la data di pagamento prevista?\n\nSe il pagamento è già stato effettuato, non tenga conto di questo messaggio.",
                    m = si(montant, |m| format!(", per un importo di {m},"))
                ),
            ),
            (Lang::It, Genre::Devis) => (
                format!("In merito al nostro preventivo{r}"),
                format!(
                    "Buongiorno,\n\nmi permetto di ricontattarla in merito al preventivo{r} che le ho inviato il {date}{m}. Ha avuto modo di esaminarlo? Resto a disposizione per parlarne o adattarlo alle sue esigenze.",
                    m = si(montant, |m| format!(" ({m})"))
                ),
            ),
            (Lang::Pt, Genre::Facture) => (
                format!("Lembrete: fatura{r}"),
                format!(
                    "Olá,\n\nSalvo erro da minha parte, a fatura{r} que lhe enviei a {date}{m} continua por pagar. Talvez se trate de um simples esquecimento: poderia confirmar-me a data prevista para o pagamento?\n\nCaso o pagamento já tenha sido efetuado, queira ignorar esta mensagem.",
                    m = si(montant, |m| format!(", no montante de {m},"))
                ),
            ),
            (Lang::Pt, Genre::Devis) => (
                format!("Seguimento do nosso orçamento{r}"),
                format!(
                    "Olá,\n\nVenho por este meio retomar o contacto a propósito do orçamento{r} que lhe enviei a {date}{m}. Já teve oportunidade de o analisar? Fico ao dispor para falarmos sobre ele ou adaptá-lo às suas necessidades.",
                    m = si(montant, |m| format!(" ({m})"))
                ),
            ),
        }
    }

    /// Deuxième relance : date limite, et pour une facture les pénalités de retard.
    fn ferme(&self) -> (String, String) {
        let (r, date, montant) = (self.r, self.date, self.montant);
        match (self.e.langue, self.e.genre) {
            (Lang::Fr, Genre::Facture) => (
                format!("Deuxième relance : facture{r}"),
                format!(
                    "Bonjour,\n\nJe reviens vers vous au sujet de la facture{r} envoyée le {date}{m}, qui reste impayée malgré ma précédente relance{rl}. Je vous remercie de bien vouloir la régler avant le {ech}.\n\n{loi}\n\nSi le paiement a été effectué entre-temps, merci de ne pas tenir compte de ce message.",
                    m = si(montant, |m| format!(", d'un montant de {m}")),
                    rl = si(self.derniere, |d| format!(" du {d}")),
                    loi = "Pour rappel, entre professionnels, tout retard de paiement entraîne de plein droit des pénalités de retard et une indemnité forfaitaire de 40 € pour frais de recouvrement (article L441-10 du Code de commerce).",
                    ech = self.echeance,
                ),
            ),
            (Lang::En, Genre::Facture) => (
                format!("Second reminder: invoice{r}"),
                format!(
                    "Hello,\n\nI am writing again about the invoice{r} sent on {date}{m}, which remains unpaid despite my previous reminder{rl}. Please settle it by {ech}.\n\n{loi}\n\nIf you have already paid, please disregard this message.",
                    m = si(montant, |m| format!(", for {m}")),
                    rl = si(self.derniere, |d| format!(" of {d}")),
                    loi = "Please note that, between businesses, late payment entitles the creditor to statutory interest and to a fixed sum in compensation for recovery costs.",
                    ech = self.echeance,
                ),
            ),
            (Lang::Es, Genre::Facture) => (
                format!("Segundo recordatorio: factura{r}"),
                format!(
                    "Hola:\n\nVuelvo a ponerme en contacto con usted en relación con la factura{r} enviada el {date}{m}, que sigue pendiente de pago a pesar de mi recordatorio anterior{rl}. Le ruego que proceda a su pago antes del {ech}.\n\n{loi}\n\nSi ya ha realizado el pago, no tenga en cuenta este mensaje.",
                    m = si(montant, |m| format!(", por un importe de {m}")),
                    rl = si(self.derniere, |d| format!(" del {d}")),
                    loi = "Le recuerdo que, entre empresas, la demora en el pago genera de pleno derecho intereses de demora y una indemnización de 40 € por costes de cobro (Ley 3/2004).",
                    ech = self.echeance,
                ),
            ),
            (Lang::De, Genre::Facture) => (
                format!("Zweite Zahlungserinnerung: Rechnung{r}"),
                format!(
                    "Guten Tag,\n\nich komme erneut auf die Rechnung{r} zurück, die ich Ihnen am {date} geschickt habe{m} und die trotz meiner Erinnerung{rl} noch offen ist. Bitte begleichen Sie sie bis zum {ech}.\n\n{loi}\n\nFalls Sie bereits bezahlt haben, betrachten Sie diese Nachricht bitte als gegenstandslos.",
                    m = si(montant, |m| format!(" (über {m})")),
                    rl = si(self.derniere, |d| format!(" vom {d}")),
                    loi = "Ich weise darauf hin, dass im Geschäftsverkehr bei Zahlungsverzug Verzugszinsen und eine Pauschale von 40 € anfallen (§ 288 BGB).",
                    ech = self.echeance,
                ),
            ),
            (Lang::It, Genre::Facture) => (
                format!("Secondo sollecito: fattura{r}"),
                format!(
                    "Buongiorno,\n\ntorno a scriverle in merito alla fattura{r} inviata il {date}{m}, che risulta ancora da pagare nonostante il mio precedente sollecito{rl}. La prego di provvedere al pagamento entro il {ech}.\n\n{loi}\n\nSe il pagamento è già stato effettuato, non tenga conto di questo messaggio.",
                    m = si(montant, |m| format!(", per un importo di {m}")),
                    rl = si(self.derniere, |d| format!(" del {d}")),
                    loi = "Le ricordo che, tra imprese, il ritardo nel pagamento comporta di diritto gli interessi di mora e un risarcimento forfettario di 40 € per i costi di recupero (D.Lgs. 231/2002).",
                    ech = self.echeance,
                ),
            ),
            (Lang::Pt, Genre::Facture) => (
                format!("Segundo lembrete: fatura{r}"),
                format!(
                    "Olá,\n\nVolto a contactá-lo a propósito da fatura{r} enviada a {date}{m}, que continua por pagar apesar do meu lembrete anterior{rl}. Agradeço que proceda ao pagamento até {ech}.\n\n{loi}\n\nCaso o pagamento já tenha sido efetuado, queira ignorar esta mensagem.",
                    m = si(montant, |m| format!(", no montante de {m}")),
                    rl = si(self.derniere, |d| format!(" de {d}")),
                    loi = "Recordo que, entre empresas, o atraso no pagamento confere direito a juros de mora e a uma indemnização de 40 € pelos custos de cobrança (Decreto-Lei n.º 62/2013).",
                    ech = self.echeance,
                ),
            ),
            (Lang::Fr, Genre::Devis) => (
                format!("Votre projet est-il toujours d'actualité ? Devis{r}"),
                format!(
                    "Bonjour,\n\nJe me permets de vous relancer au sujet du devis{r} envoyé le {date}{m}. Votre projet est-il toujours d'actualité ? Si ce devis ne correspond pas tout à fait à vos attentes, dites-moi ce qui ne convient pas : je peux l'adapter (contenu, délais ou prix).",
                    m = si(montant, |m| format!(" ({m})")),
                ),
            ),
            (Lang::En, Genre::Devis) => (
                format!("Is your project still going ahead? Quote{r}"),
                format!(
                    "Hello,\n\nI am following up again on the quote{r} sent on {date}{m}. Is your project still going ahead? If the quote does not quite meet your expectations, let me know what does not suit you: I can adjust it (scope, timing or price).",
                    m = si(montant, |m| format!(" ({m})")),
                ),
            ),
            (Lang::Es, Genre::Devis) => (
                format!("¿Sigue adelante su proyecto? Presupuesto{r}"),
                format!(
                    "Hola:\n\nVuelvo a escribirle sobre el presupuesto{r} enviado el {date}{m}. ¿Sigue adelante su proyecto? Si el presupuesto no se ajusta del todo a lo que busca, dígame qué no le convence: puedo adaptarlo (contenido, plazos o precio).",
                    m = si(montant, |m| format!(" ({m})")),
                ),
            ),
            (Lang::De, Genre::Devis) => (
                format!("Ist Ihr Vorhaben noch aktuell? Angebot{r}"),
                format!(
                    "Guten Tag,\n\nich melde mich noch einmal wegen des Angebots{r}, das ich Ihnen am {date} geschickt habe{m}. Ist Ihr Vorhaben noch aktuell? Falls das Angebot nicht ganz Ihren Vorstellungen entspricht, sagen Sie mir, was nicht passt: Ich kann es anpassen (Umfang, Termine oder Preis).",
                    m = si(montant, |m| format!(" ({m})")),
                ),
            ),
            (Lang::It, Genre::Devis) => (
                format!("Il suo progetto è ancora attuale? Preventivo{r}"),
                format!(
                    "Buongiorno,\n\ntorno a scriverle in merito al preventivo{r} inviato il {date}{m}. Il suo progetto è ancora attuale? Se il preventivo non corrisponde del tutto alle sue aspettative, mi dica cosa non va: posso adattarlo (contenuto, tempi o prezzo).",
                    m = si(montant, |m| format!(" ({m})")),
                ),
            ),
            (Lang::Pt, Genre::Devis) => (
                format!("O seu projeto continua de pé? Orçamento{r}"),
                format!(
                    "Olá,\n\nVolto a contactá-lo a propósito do orçamento{r} enviado a {date}{m}. O seu projeto continua de pé? Se o orçamento não corresponder totalmente ao que pretende, diga-me o que não lhe convém: posso adaptá-lo (conteúdo, prazos ou preço).",
                    m = si(montant, |m| format!(" ({m})")),
                ),
            ),
        }
    }

    /// Troisième relance : dernier rappel avant mise en demeure, ou devis classé.
    fn dernier_avis(&self) -> (String, String) {
        let (r, date, montant) = (self.r, self.date, self.montant);
        match (self.e.langue, self.e.genre) {
            (Lang::Fr, Genre::Facture) => (
                format!("Dernier rappel avant mise en demeure : facture{r}"),
                format!(
                    "Bonjour,\n\nMalgré mes relances précédentes{rl}, la facture{r} envoyée le {date}{m} reste impayée. Sans règlement avant le {ech}, je devrai vous adresser une mise en demeure de payer, puis engager les démarches de recouvrement.\n\n{loi}\n\nSi vous rencontrez une difficulté, une solution reste possible, par exemple un paiement échelonné : contactez-moi rapidement.",
                    m = si(montant, |m| format!(", d'un montant de {m},")),
                    rl = si(self.toutes, |d| format!(" ({d})")),
                    loi = "Pour rappel, entre professionnels, tout retard de paiement entraîne de plein droit des pénalités de retard et une indemnité forfaitaire de 40 € pour frais de recouvrement (article L441-10 du Code de commerce).",
                    ech = self.echeance,
                ),
            ),
            (Lang::En, Genre::Facture) => (
                format!("Final reminder before formal notice: invoice{r}"),
                format!(
                    "Hello,\n\nDespite my previous reminders{rl}, the invoice{r} sent on {date}{m} remains unpaid. If payment is not received by {ech}, I will have to send you a formal notice to pay and then take steps to recover the debt.\n\n{loi}\n\nIf you are having difficulties, a solution is still possible, such as payment in instalments: please contact me quickly.",
                    m = si(montant, |m| format!(", for {m},")),
                    rl = si(self.toutes, |d| format!(" ({d})")),
                    loi = "Please note that, between businesses, late payment entitles the creditor to statutory interest and to a fixed sum in compensation for recovery costs.",
                    ech = self.echeance,
                ),
            ),
            (Lang::Es, Genre::Facture) => (
                format!("Último aviso antes del requerimiento de pago: factura{r}"),
                format!(
                    "Hola:\n\nA pesar de mis recordatorios anteriores{rl}, la factura{r} enviada el {date}{m} sigue pendiente de pago. Si no recibo el pago antes del {ech}, tendré que enviarle un requerimiento formal de pago e iniciar los trámites de cobro.\n\n{loi}\n\nSi tiene alguna dificultad, todavía es posible encontrar una solución, por ejemplo un pago fraccionado: póngase en contacto conmigo cuanto antes.",
                    m = si(montant, |m| format!(", por un importe de {m},")),
                    rl = si(self.toutes, |d| format!(" ({d})")),
                    loi = "Le recuerdo que, entre empresas, la demora en el pago genera de pleno derecho intereses de demora y una indemnización de 40 € por costes de cobro (Ley 3/2004).",
                    ech = self.echeance,
                ),
            ),
            (Lang::De, Genre::Facture) => (
                format!("Letzte Mahnung: Rechnung{r}"),
                format!(
                    "Guten Tag,\n\ntrotz meiner bisherigen Erinnerungen{rl} ist die Rechnung{r}, die ich Ihnen am {date} geschickt habe{m}, weiterhin offen. Geht die Zahlung nicht bis zum {ech} ein, muss ich ohne weitere Ankündigung Schritte zur Einziehung der Forderung einleiten.\n\n{loi}\n\nFalls Sie Schwierigkeiten haben, ist eine Lösung weiterhin möglich, etwa eine Ratenzahlung: Bitte melden Sie sich rasch bei mir.",
                    m = si(montant, |m| format!(" (über {m})")),
                    rl = si(self.toutes, |d| format!(" ({d})")),
                    loi = "Ich weise darauf hin, dass im Geschäftsverkehr bei Zahlungsverzug Verzugszinsen und eine Pauschale von 40 € anfallen (§ 288 BGB).",
                    ech = self.echeance,
                ),
            ),
            (Lang::It, Genre::Facture) => (
                format!("Ultimo sollecito prima della diffida: fattura{r}"),
                format!(
                    "Buongiorno,\n\nnonostante i miei precedenti solleciti{rl}, la fattura{r} inviata il {date}{m} risulta ancora da pagare. Senza il pagamento entro il {ech}, dovrò inviarle una diffida ad adempiere e avviare le procedure di recupero del credito.\n\n{loi}\n\nIn caso di difficoltà, una soluzione è ancora possibile, ad esempio un pagamento rateale: mi contatti al più presto.",
                    m = si(montant, |m| format!(", per un importo di {m},")),
                    rl = si(self.toutes, |d| format!(" ({d})")),
                    loi = "Le ricordo che, tra imprese, il ritardo nel pagamento comporta di diritto gli interessi di mora e un risarcimento forfettario di 40 € per i costi di recupero (D.Lgs. 231/2002).",
                    ech = self.echeance,
                ),
            ),
            (Lang::Pt, Genre::Facture) => (
                format!("Último lembrete antes da interpelação: fatura{r}"),
                format!(
                    "Olá,\n\nApesar dos meus lembretes anteriores{rl}, a fatura{r} enviada a {date}{m} continua por pagar. Sem o pagamento até {ech}, terei de lhe enviar uma interpelação formal para pagamento e iniciar as diligências de cobrança.\n\n{loi}\n\nSe estiver com dificuldades, ainda é possível encontrar uma solução, por exemplo um pagamento em prestações: contacte-me com a maior brevidade.",
                    m = si(montant, |m| format!(", no montante de {m},")),
                    rl = si(self.toutes, |d| format!(" ({d})")),
                    loi = "Recordo que, entre empresas, o atraso no pagamento confere direito a juros de mora e a uma indemnização de 40 € pelos custos de cobrança (Decreto-Lei n.º 62/2013).",
                    ech = self.echeance,
                ),
            ),
            (Lang::Fr, Genre::Devis) => (
                format!("Dernière relance : devis{r}"),
                format!(
                    "Bonjour,\n\nSans nouvelles de votre part au sujet du devis{r} envoyé le {date}{m}, je suppose que votre projet a évolué. Sauf réponse avant le {ech}, je considérerai ce devis comme sans suite, sans aucun engagement de votre part.\n\nJe reste bien sûr à votre disposition si le projet redevient d'actualité.",
                    m = si(montant, |m| format!(" ({m})")),
                    ech = self.echeance,
                ),
            ),
            (Lang::En, Genre::Devis) => (
                format!("Last follow-up: quote{r}"),
                format!(
                    "Hello,\n\nAs I have not heard back about the quote{r} sent on {date}{m}, I assume your plans have changed. Unless I hear from you by {ech}, I will consider the quote closed, with no commitment on your part.\n\nI remain at your disposal should the project come back on the table.",
                    m = si(montant, |m| format!(" ({m})")),
                    ech = self.echeance,
                ),
            ),
            (Lang::Es, Genre::Devis) => (
                format!("Último seguimiento: presupuesto{r}"),
                format!(
                    "Hola:\n\nAl no tener noticias suyas sobre el presupuesto{r} enviado el {date}{m}, supongo que su proyecto ha cambiado. Salvo respuesta antes del {ech}, daré este presupuesto por cerrado, sin ningún compromiso por su parte.\n\nQuedo, por supuesto, a su disposición si el proyecto vuelve a estar de actualidad.",
                    m = si(montant, |m| format!(" ({m})")),
                    ech = self.echeance,
                ),
            ),
            (Lang::De, Genre::Devis) => (
                format!("Letzte Nachfrage: Angebot{r}"),
                format!(
                    "Guten Tag,\n\nda ich zu dem Angebot{r}, das ich Ihnen am {date} geschickt habe{m}, nichts von Ihnen gehört habe, nehme ich an, dass sich Ihr Vorhaben geändert hat. Sofern ich bis zum {ech} keine Antwort erhalte, betrachte ich das Angebot als erledigt, selbstverständlich ohne jede Verpflichtung für Sie.\n\nWenn das Vorhaben wieder aktuell wird, bin ich gern für Sie da.",
                    m = si(montant, |m| format!(" ({m})")),
                    ech = self.echeance,
                ),
            ),
            (Lang::It, Genre::Devis) => (
                format!("Ultimo sollecito: preventivo{r}"),
                format!(
                    "Buongiorno,\n\nnon avendo ricevuto notizie in merito al preventivo{r} inviato il {date}{m}, suppongo che il suo progetto sia cambiato. Salvo risposta entro il {ech}, considererò il preventivo come chiuso, senza alcun impegno da parte sua.\n\nResto naturalmente a disposizione se il progetto dovesse tornare d'attualità.",
                    m = si(montant, |m| format!(" ({m})")),
                    ech = self.echeance,
                ),
            ),
            (Lang::Pt, Genre::Devis) => (
                format!("Último contacto: orçamento{r}"),
                format!(
                    "Olá,\n\nNão tendo tido notícias suas sobre o orçamento{r} enviado a {date}{m}, presumo que o seu projeto tenha mudado. Salvo resposta até {ech}, darei este orçamento por encerrado, sem qualquer compromisso da sua parte.\n\nFico, naturalmente, ao dispor caso o projeto volte a ser atual.",
                    m = si(montant, |m| format!(" ({m})")),
                    ech = self.echeance,
                ),
            ),
        }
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

/// La lettre « Relance de facture » (ou, au ton « dernier avis », la « Mise en demeure
/// de payer ») dans la langue du document, et ses réponses déjà remplies : numéro,
/// date et montant de la facture, client, échéance à huit jours, et ce que le document
/// d'origine sait de l'expéditeur (entreprise, adresse, ville, nom). `None` pour un
/// devis.
pub fn lettre(
    e: &Envoi,
    ton: Ton,
    aujourdhui: Jour,
) -> Option<(crate::modele::Modele, BTreeMap<String, String>)> {
    if e.genre != Genre::Facture {
        return None;
    }
    let n = match ton {
        Ton::DernierAvis => crate::lettres::MISE_EN_DEMEURE_DE_PAYER,
        Ton::Courtois | Ton::Ferme => crate::lettres::RELANCE_FACTURE,
    };
    let m = crate::lettres::lettre(n, e.langue)?;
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
    // Après un règlement partiel, la lettre réclame le reste exact.
    let montant = match e.reste_du() {
        Some(r) if !e.paiements.is_empty() => format!("{r:.2}"),
        _ => e.montant.clone(),
    };
    mettre("montant", montant);
    mettre("destinataire", e.client.clone());
    mettre("date", aujourdhui.iso());
    mettre("echeance", aujourdhui.plus(DELAI_REGLEMENT).iso());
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
                let c = courriel(&e, Ton::Courtois, "Marie Martin", jour("2026-12-14"));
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
                let c = courriel(&e, Ton::Courtois, "", jour("2026-12-14"));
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
        let c = courriel(&e, Ton::Courtois, "", jour("2026-12-14"));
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
            let (m, r) = lettre(&e, Ton::Courtois, jour("2026-12-14")).unwrap();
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
        assert!(lettre(&devis, Ton::DernierAvis, Jour(0)).is_none());
    }

    #[test]
    fn relance_graduee() {
        let mut e = Envoi {
            genre: Genre::Facture,
            numero: "F-9".into(),
            a: "marc@x.fr".into(),
            montant: "1200".into(),
            envoye_le: "2026-11-01".into(),
            rappel_le: "2026-11-16".into(),
            ..Envoi::default()
        };
        // Le ton monte d'un cran à chaque relance restée sans effet.
        assert_eq!(ton(&e), Ton::Courtois);
        e.relancee(jour("2026-11-16"));
        assert_eq!(e.relances_le, vec!["2026-11-16"]);
        assert_eq!(ton(&e), Ton::Ferme);
        let c = courriel(&e, ton(&e), "", jour("2026-12-01"));
        assert_eq!(c.objet, "Deuxième relance : facture n°\u{a0}F-9");
        assert!(
            c.corps
                .contains("malgré ma précédente relance du 16 novembre 2026")
        );
        assert!(c.corps.contains("avant le 9 décembre 2026"), "{}", c.corps);
        assert!(c.corps.contains("40 €") && c.corps.contains("L441-10"));
        e.relancee(jour("2026-12-01"));
        assert_eq!(ton(&e), Ton::DernierAvis);
        let c = courriel(&e, ton(&e), "", jour("2026-12-16"));
        assert!(c.objet.starts_with("Dernier rappel avant mise en demeure"));
        assert!(
            c.corps
                .contains("relances précédentes (16 novembre 2026, 1er décembre 2026)"),
            "{}",
            c.corps
        );
        assert!(c.corps.contains("mise en demeure"));
        // Au-delà, le ton reste au dernier avis et la liste des dates reste bornée.
        for _ in 0..10 {
            e.relancee(jour("2026-12-20"));
        }
        assert_eq!(ton(&e), Ton::DernierAvis);
        assert_eq!(e.relances_le.len(), MAX_DATES_RELANCE);
        // Un devis n'est jamais menacé : il est classé sans suite.
        let devis = Envoi {
            genre: Genre::Devis,
            ..e.clone()
        };
        let c = courriel(&devis, Ton::DernierAvis, "", jour("2026-12-16"));
        assert!(c.corps.contains("sans suite") && !c.corps.contains("demeure"));
        assert!(
            !courriel(&devis, Ton::Ferme, "", jour("2026-12-16"))
                .corps
                .contains("40 €")
        );
        // La lettre devient la mise en demeure au dernier avis.
        let (m, r) = lettre(&e, Ton::DernierAvis, jour("2026-12-16")).unwrap();
        assert_eq!(m.icone, "📮");
        assert_eq!(r.get("échéance").map(String::as_str), Some("2026-12-24"));
        let (m, _) = lettre(&e, Ton::Ferme, jour("2026-12-16")).unwrap();
        assert_eq!(m.icone, "🔔");
    }

    #[test]
    fn courriels_gradues_dans_six_langues() {
        for l in Lang::ALL {
            for g in [Genre::Facture, Genre::Devis] {
                for t in Ton::TOUS {
                    for (numero, montant, dates) in [
                        (
                            "3",
                            "1200",
                            vec!["2026-11-16".to_string(), "2026-12-01".into()],
                        ),
                        ("", "", vec![]),
                    ] {
                        let e = Envoi {
                            genre: g,
                            numero: numero.into(),
                            a: "marc@x.fr".into(),
                            montant: montant.into(),
                            envoye_le: "2026-11-01".into(),
                            relances_le: dates,
                            langue: l,
                            ..Envoi::default()
                        };
                        let c = courriel(&e, t, "Marie Martin", jour("2026-12-14"));
                        let ou = format!("{l:?} {g:?} {t:?}");
                        assert!(
                            !c.objet.trim().is_empty() && !c.objet.contains("  "),
                            "{ou}"
                        );
                        if !numero.is_empty() {
                            assert!(c.objet.ends_with('3'), "{ou} : {}", c.objet);
                            assert!(c.corps.contains("200"), "{ou} : {}", c.corps);
                        }
                        // L'échéance (22 décembre) : à partir de la deuxième relance
                        // d'une facture, au dernier message pour un devis.
                        assert_eq!(
                            c.corps.contains("22"),
                            t == Ton::DernierAvis || (t == Ton::Ferme && g == Genre::Facture),
                            "{ou} : {}",
                            c.corps
                        );
                        assert!(c.corps.contains("2026"), "{ou}");
                        assert!(c.corps.trim_end().ends_with("Marie Martin"), "{ou}");
                        for faute in ["  ", " ,", ",,", "()", "{", "}", " .", "( "] {
                            assert!(!c.corps.contains(faute), "{ou} « {faute} » : {}", c.corps);
                        }
                        // Pénalités de retard : seulement pour une facture, pas au
                        // premier courriel.
                        assert_eq!(
                            c.corps.contains("40 €"),
                            g == Genre::Facture && t != Ton::Courtois && l != Lang::En,
                            "{ou}"
                        );
                    }
                }
            }
        }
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
        // Sans les dates des relances (suivi d'avant la relance graduée), le ton se
        // déduit du nombre et le courriel reste correct.
        let e2: Envoi = serde_json::from_str(
            r#"{"genre":"facture","numero":"3","relances":2,"envoye_le":"2026-11-01"}"#,
        )
        .unwrap();
        assert!(e2.relances_le.is_empty());
        assert_eq!(ton(&e2), Ton::DernierAvis);
        let c = courriel(&e2, ton(&e2), "", jour("2026-12-14"));
        assert!(
            c.corps
                .contains("Malgré mes relances précédentes, la facture")
        );
        let l: Vec<Envoi> = serde_json::from_str("[]").unwrap();
        assert!(l.is_empty());
        let rond: Envoi = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(rond, e);
    }

    /// Une facture envoyée à `a` le `envoye`, réglée le `regle` (vide : en attente).
    fn reglee(n: &str, a: &str, envoye: &str, regle: &str) -> Envoi {
        let mut e = Envoi {
            numero: n.into(),
            client: "Marc".into(),
            a: a.into(),
            envoye_le: envoye.into(),
            rappel_le: jour(envoye).plus(DELAI).iso(),
            ..Envoi::default()
        };
        if !regle.is_empty() {
            e.regler(jour(regle));
        }
        e
    }

    #[test]
    fn le_bon_moment_pour_relancer() {
        let mut l = Vec::new();
        // Un seul règlement : pas encore une habitude, rappel à quinze jours.
        ajouter(&mut l, reglee("1", "marc@x.fr", "2026-09-01", "2026-10-03"));
        assert_eq!(l[0].delai_de_reglement(), Some(32));
        assert_eq!(l[0].regle_le, "2026-10-03");
        let nouvelle = reglee("3", "MARC@x.fr", "2026-12-01", "");
        assert!(habitude(&l, &nouvelle).is_none());
        // Deux règlements (32 et 30 jours) : Marc paie en 31 jours d'habitude.
        ajouter(&mut l, reglee("2", "marc@x.fr", "2026-10-10", "2026-11-09"));
        let h = habitude(&l, &nouvelle).unwrap();
        assert_eq!(
            h,
            Habitude {
                jours: 31,
                reglements: 2
            }
        );
        assert_eq!(h.retard(), 16);
        assert_eq!(h.premier_rappel(), 34);
        // La nouvelle facture n'est pas relancée au quinzième jour, mais au 34e.
        ajouter(&mut l, nouvelle);
        assert_eq!(l[2].rappel_le, "2027-01-04");
        assert!(a_relancer(&l, jour("2026-12-20")).is_empty());
        // « Pas d'inquiétude » seulement passé les quinze jours ordinaires.
        assert!(sans_inquietude(&l, jour("2026-12-10")).is_empty());
        assert_eq!(
            sans_inquietude(&l, jour("2026-12-20")),
            vec![(2, h, jour("2027-01-04"))]
        );
        assert_eq!(a_relancer(&l, jour("2027-01-04")), vec![2]);
        assert!(sans_inquietude(&l, jour("2027-01-04")).is_empty());
        // Un autre client, ou un devis du même client, n'en profite pas.
        let autre = reglee("9", "lea@y.fr", "2026-12-01", "");
        assert!(habitude(&l, &autre).is_none());
        let devis = Envoi {
            genre: Genre::Devis,
            ..reglee("4", "marc@x.fr", "2026-12-01", "")
        };
        assert!(habitude(&l, &devis).is_none());
        // Sans adresse, le nom du client suffit.
        let sans_adresse = reglee("5", "", "2026-12-01", "");
        assert_eq!(habitude(&l, &sans_adresse).map(|h| h.jours), Some(31));
        let mut l2 = vec![
            reglee("1", "", "2026-09-01", "2026-09-06"),
            reglee("2", "", "2026-10-01", "2026-10-05"),
        ];
        let rapide = habitude(&l2, &sans_adresse).unwrap();
        assert_eq!(rapide.jours, 5);
        // Un client qui paie vite est rappelé plus tôt, mais jamais avant une semaine.
        assert_eq!(rapide.premier_rappel(), 8);
        ajouter(&mut l2, sans_adresse);
        assert_eq!(l2[2].rappel_le, "2026-12-09");
        // Un renvoi de la même facture ne compte pas dans son propre historique, et
        // une affaire relancée garde son rythme.
        let mut relancee = reglee("6", "", "2026-12-01", "");
        relancee.relances = 1;
        relancee.rappel_le = "2026-12-03".into();
        ajouter(&mut l2, relancee);
        assert_eq!(l2[3].rappel_le, "2026-12-03");
        // Un très mauvais payeur : premier rappel plafonné.
        let lents = vec![
            reglee("1", "z@z.fr", "2026-01-01", "2026-06-01"),
            reglee("2", "z@z.fr", "2026-02-01", "2026-07-01"),
        ];
        let h = habitude(&lents, &reglee("3", "z@z.fr", "2026-12-01", "")).unwrap();
        assert_eq!(h.premier_rappel(), PREMIER_RAPPEL_MAX);
    }

    #[test]
    fn habitude_robuste() {
        let a = "marc@x.fr";
        let nouvelle = reglee("99", a, "2026-12-01", "");
        // Dates impossibles ou absentes : ignorées sans paniquer.
        let mut l = vec![
            reglee("1", a, "2026-09-01", "2026-08-01"),
            reglee("2", a, "2026-09-01", "2028-01-01"),
            Envoi {
                envoye_le: String::new(),
                ..reglee("3", a, "2026-09-01", "2026-09-01")
            },
            reglee("4", a, "2026-09-01", ""),
        ];
        l[3].clos = true;
        l.push(Envoi {
            regle_le: "pas une date".into(),
            clos: true,
            ..reglee("5", a, "2026-09-01", "")
        });
        assert!(habitude(&l, &nouvelle).is_none());
        // Médiane des six règlements les plus récents : un retard exceptionnel ancien
        // ne fausse rien, et le client qui change d'habitude est suivi.
        let mut l = vec![reglee("0", a, "2025-01-01", "2025-06-01")];
        for (i, d) in [10, 12, 11, 40, 13, 9].iter().enumerate() {
            let envoi = jour("2026-01-01").plus(30 * i as i64);
            l.push(reglee(
                &format!("{}", i + 1),
                a,
                &envoi.iso(),
                &envoi.plus(*d).iso(),
            ));
        }
        assert_eq!(
            habitude(&l, &nouvelle),
            Some(Habitude {
                jours: 12,
                reglements: 6
            })
        );
        // Rouvrir une affaire efface sa date de règlement.
        l[1].rouvrir(jour("2026-12-01"));
        assert!(!l[1].clos && l[1].regle_le.is_empty());
        assert_eq!(l[1].rappel_le, "2026-12-16");
        assert_eq!(habitude(&l, &nouvelle).unwrap().reglements, 6);
        // Un ancien suivi (sans date de règlement) se relit.
        let ancien: Envoi =
            serde_json::from_str(r#"{"numero":"3","clos":true,"envoye_le":"2026-11-01"}"#).unwrap();
        assert!(ancien.regle_le.is_empty());
        assert_eq!(ancien.delai_de_reglement(), None);
    }

    #[test]
    fn reglee_quand() {
        let mut e = reglee("1", "marc@x.fr", "2026-12-01", "");
        // Hier, la semaine dernière : la date choisie est retenue.
        e.regler_le(jour("2026-12-10"), jour("2026-12-14"));
        assert_eq!(e.regle_le, "2026-12-10");
        assert_eq!(e.delai_de_reglement(), Some(9));
        // Jamais avant l'envoi ni dans le futur.
        e.regler_le(jour("2026-11-01"), jour("2026-12-14"));
        assert_eq!(e.regle_le, "2026-12-01");
        e.regler_le(jour("2027-01-01"), jour("2026-12-14"));
        assert_eq!(e.regle_le, "2026-12-14");
        // Envoi sans date, ou daté du futur : aujourd'hui au plus tard.
        let mut sans = Envoi::default();
        sans.regler_le(jour("2026-12-12"), jour("2026-12-14"));
        assert_eq!(sans.regle_le, "2026-12-12");
        let mut futur = reglee("2", "", "2027-03-01", "");
        futur.regler_le(jour("2026-12-12"), jour("2026-12-14"));
        assert_eq!(futur.regle_le, "2026-12-14");
        assert!(futur.clos);
    }

    #[test]
    fn le_client_qui_ralentit() {
        let a = "marc@x.fr";
        // Marc paie en 5 jours d'habitude.
        let mut l = vec![
            reglee("1", a, "2026-09-01", "2026-09-06"),
            reglee("2", a, "2026-10-01", "2026-10-06"),
        ];
        let e = reglee("3", a, "2026-12-01", "");
        assert_eq!(retard_inhabituel(&l, &e, jour("2026-12-08")), None);
        // Douze jours sans nouvelles : retard inhabituel, avant les quinze jours.
        let h = retard_inhabituel(&l, &e, jour("2026-12-13")).unwrap();
        assert_eq!(h.jours, 5);
        // Un client lent (31 jours) n'est « inhabituel » qu'au double : 62 jours.
        let lents = vec![
            reglee("1", a, "2026-06-01", "2026-07-02"),
            reglee("2", a, "2026-08-01", "2026-09-01"),
        ];
        assert_eq!(retard_inhabituel(&lents, &e, jour("2027-01-31")), None);
        assert!(retard_inhabituel(&lents, &e, jour("2027-02-01")).is_some());
        // Affaire close, ou client inconnu : rien.
        let mut close = e.clone();
        close.regler(jour("2026-12-20"));
        assert_eq!(retard_inhabituel(&l, &close, jour("2027-01-15")), None);
        assert_eq!(retard_inhabituel(&[], &e, jour("2027-01-15")), None);
        // Des délais qui s'allongent : 5 → 10 → 18, puis 10 → 18 → 27 jours.
        assert_eq!(ralentit(&l, &e), None);
        l.push(reglee("4", a, "2026-10-10", "2026-10-20"));
        l.push(reglee("5", a, "2026-10-20", "2026-11-07"));
        assert_eq!(ralentit(&l, &e), Some([5, 10, 18]));
        l.push(reglee("6", a, "2026-11-01", "2026-11-28"));
        assert_eq!(ralentit(&l, &e), Some([10, 18, 27]));
        // Ordre des règlements, pas des envois ; un retour à la normale efface tout.
        l.push(reglee("7", a, "2026-11-20", "2026-11-29"));
        assert_eq!(ralentit(&l, &e), None);
        // Légère hausse (10 → 11 → 12) : pas d'alerte.
        let stable = vec![
            reglee("1", a, "2026-09-01", "2026-09-11"),
            reglee("2", a, "2026-10-01", "2026-10-12"),
            reglee("3", a, "2026-11-01", "2026-11-13"),
        ];
        assert_eq!(ralentit(&stable, &e), None);
    }

    #[test]
    fn reglements_partiels() {
        let j = jour("2026-12-14");
        let mut e = reglee("3", "marc@exemple.fr", "2026-11-01", "");
        e.montant = "1200".into();
        e.langue = Lang::Fr;
        // Un virement d'avant l'envoi est ramené à la date d'envoi ; rien d'invalide.
        e.encaisser(f64::NAN, j, j, false);
        e.encaisser(0.0, j, j, false);
        assert!(e.paiements.is_empty());
        e.encaisser(500.0, jour("2026-10-01"), j, false);
        assert_eq!(e.paiements[0].le, "2026-11-01");
        assert_eq!(e.reste_du(), Some(700.0));
        assert_eq!(e.ecart_accepte(), None);
        // La relance mentionne le reste exact, juste après le rappel de la facture.
        let c = courriel(&e, Ton::Courtois, "Max", j);
        let p = phrase_partielle(&e).unwrap();
        assert!(
            p.starts_with("Je vous remercie pour votre règlement partiel (500,00"),
            "{p}"
        );
        assert!(
            p.contains("novembre 2026) : il reste 700,00")
                && p.ends_with("à régler sur cette facture."),
            "{p}"
        );
        assert!(c.corps.contains(&p), "{}", c.corps);
        let i = c.corps.find("règlement partiel").unwrap();
        assert!(i > c.corps.find("reste à ce jour impayée").unwrap());
        assert!(i < c.corps.find("Bien cordialement").unwrap());
        for l in [Lang::En, Lang::Es, Lang::De, Lang::It, Lang::Pt] {
            let mut x = e.clone();
            x.langue = l;
            let p = phrase_partielle(&x).unwrap();
            assert!(p.contains("700") && p.contains("500"), "{l:?} : {p}");
            assert!(courriel(&x, Ton::Ferme, "", j).corps.contains(&p));
        }
        // La lettre réclame le reste.
        let (_, r) = lettre(&e, Ton::Courtois, j).unwrap();
        assert!(r.values().any(|v| v == "700.00"), "{r:?}");
        // Un renvoi de la facture garde l'acompte.
        let mut liste = vec![e.clone()];
        let mut renvoi = e.clone();
        renvoi.paiements.clear();
        ajouter(&mut liste, renvoi);
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].reste_du(), Some(700.0));
        // Le reste arrive : réglée, sans écart ; « Suivre à nouveau » retire ce
        // dernier virement mais garde l'acompte.
        e.encaisser(700.0, j, j, false);
        assert!(e.clos && e.ecart_accepte().is_none());
        assert_eq!(phrase_partielle(&e), None);
        e.rouvrir(j);
        assert!(!e.clos);
        assert_eq!(e.reste_du(), Some(700.0));
        // « Facture réglée » sans montant après un acompte : le reste est compté,
        // pas pris pour un écart.
        let mut f = e.clone();
        f.regler_le(j, j);
        assert!(f.clos && f.ecart_accepte().is_none());
        assert_eq!(f.deja_recu(), 1200.0);
        // Les règlements restent bornés, total exact.
        for _ in 0..40 {
            e.encaisser(1.0, j, j, false);
        }
        assert!(e.paiements.len() <= MAX_PAIEMENTS);
        assert_eq!(e.deja_recu(), 540.0);
    }

    #[test]
    fn anciens_envois_sans_paiements() {
        // Un suivi enregistré avant « Le virement qui ne tombe pas juste ».
        let e: Envoi = serde_json::from_str(
            r#"{"genre":"facture","numero":"3","montant":"1200","clos":true,"regle_le":"2026-12-01","envoye_le":"2026-11-01"}"#,
        )
        .unwrap();
        assert!(e.paiements.is_empty());
        assert_eq!(e.reste_du(), Some(1200.0));
        assert_eq!(e.ecart_accepte(), None);
        assert_eq!(phrase_partielle(&e), None);
        let rond: Envoi = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(rond, e);
    }
}
