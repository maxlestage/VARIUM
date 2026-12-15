//! « Le client de l'année » : à partir des factures suivies pour les relances, un
//! petit bilan par client pour une année — chiffre facturé, déjà réglé, délai moyen
//! de règlement —, avec le meilleur payeur, les clients à surveiller (facture en
//! attente depuis longtemps, délais qui s'allongent) et les plus fidèles, à qui
//! Varium prépare une lettre (ou un courriel) de remerciement dans la langue de leurs
//! factures.
//!
//! Proposé à l'accueil à partir du 15 décembre (pour l'année qui s'achève) et tout
//! le mois de janvier (pour l'année écoulée). Tout est pur ici : la date du jour est
//! passée en paramètre.

use crate::envoi::Courriel;
use crate::lang::Lang;
use crate::relance::{Envoi, Genre, Jour, centime, s_allonge};
use crate::releve::libre;

/// Une facture en attente depuis au moins ce nombre de jours rend le client « à
/// surveiller ».
pub const ATTENTE_A_SURVEILLER: i64 = 45;

/// Nombre de clients fidèles mis en avant au plus.
const FIDELES_MAX: usize = 3;

/// Factures dans l'année pour être compté parmi les fidèles.
const FIDELE_FACTURES_MIN: usize = 2;

/// Délai moyen (en jours) en dessous duquel la lettre remercie aussi pour la
/// ponctualité des règlements.
const PONCTUEL: i64 = 30;

/// Pourquoi un client est à surveiller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vigilance {
    /// Sa plus ancienne facture de l'année attend depuis `jours` jours.
    Attente { numero: String, jours: i64 },
    /// Ses trois derniers délais de règlement s'allongent (« 10 → 18 → 27 jours »).
    Ralentit([i64; 3]),
}

/// Un client dans le bilan de l'année.
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    /// Le client tel qu'on l'appelle (« Marc », « Atelier Dupuis »).
    pub client: String,
    /// Son adresse électronique.
    pub a: String,
    /// La langue de sa facture la plus récente.
    pub langue: Lang,
    /// Factures de l'année.
    pub factures: usize,
    /// Total facturé dans l'année (montants connus).
    pub facture: f64,
    /// Déjà réglé sur ces factures.
    pub regle: f64,
    /// Factures de l'année encore en attente.
    pub en_attente: usize,
    /// Délai moyen de règlement des factures de l'année réglées avec une date.
    pub delai_moyen: Option<i64>,
    /// Nombre de règlements datés sur lesquels repose ce délai.
    pub reglements: usize,
    /// Une raison de garder un œil sur ce client.
    pub vigilance: Option<Vigilance>,
    /// Indice (dans le suivi) de sa facture la plus récente de l'année : pour ouvrir
    /// son relevé de compte.
    pub derniere: usize,
}

impl Client {
    /// Reste à payer sur les factures de l'année.
    pub fn du(&self) -> f64 {
        centime((self.facture - self.regle).max(0.0))
    }

    /// Règle-t-il vite et sans retard en cours ?
    pub fn ponctuel(&self) -> bool {
        self.en_attente == 0 && self.delai_moyen.is_some_and(|d| d <= PONCTUEL)
    }
}

/// Le bilan d'une année.
#[derive(Debug, Clone, PartialEq)]
pub struct Bilan {
    pub annee: i32,
    /// Les clients, du plus gros chiffre au plus petit.
    pub clients: Vec<Client>,
    /// Factures dont le montant n'a pas été trouvé (hors des totaux).
    pub sans_montant: usize,
}

impl Bilan {
    /// Nombre de factures de l'année.
    pub fn factures(&self) -> usize {
        self.clients.iter().map(|c| c.factures).sum()
    }

    /// Total facturé.
    pub fn facture(&self) -> f64 {
        centime(self.clients.iter().map(|c| c.facture).sum())
    }

    /// Total déjà réglé.
    pub fn regle(&self) -> f64 {
        centime(self.clients.iter().map(|c| c.regle).sum())
    }

    /// Délai moyen de règlement, tous clients confondus (pondéré par les règlements).
    pub fn delai_moyen(&self) -> Option<i64> {
        let (somme, n) = self
            .clients
            .iter()
            .filter_map(|c| Some((c.delai_moyen? * c.reglements as i64, c.reglements)))
            .fold((0, 0), |(s, n), (x, k)| (s + x, n + k));
        (n > 0).then(|| (somme as f64 / n as f64).round() as i64)
    }

    /// Le meilleur payeur : le délai moyen le plus court sur au moins deux règlements,
    /// sans facture en retard ; seulement si au moins deux clients ont un délai connu
    /// (sinon il n'y a personne à départager).
    pub fn meilleur_payeur(&self) -> Option<usize> {
        let connus = self
            .clients
            .iter()
            .filter(|c| c.delai_moyen.is_some())
            .count();
        if connus < 2 {
            return None;
        }
        self.clients
            .iter()
            .enumerate()
            .filter(|(_, c)| c.reglements >= 2 && c.vigilance.is_none())
            .min_by(|(_, x), (_, y)| {
                x.delai_moyen
                    .cmp(&y.delai_moyen)
                    .then(y.facture.total_cmp(&x.facture))
            })
            .map(|(i, _)| i)
    }

    /// Les clients à surveiller, dans l'ordre du bilan.
    pub fn a_surveiller(&self) -> Vec<usize> {
        (0..self.clients.len())
            .filter(|&i| self.clients[i].vigilance.is_some())
            .collect()
    }

    /// Les plus fidèles : au moins deux factures dans l'année, rien à surveiller, du
    /// plus gros chiffre au plus petit (trois au plus).
    pub fn fideles(&self) -> Vec<usize> {
        (0..self.clients.len())
            .filter(|&i| {
                let c = &self.clients[i];
                c.factures >= FIDELE_FACTURES_MIN && c.vigilance.is_none()
            })
            .take(FIDELES_MAX)
            .collect()
    }
}

/// L'année d'un jour.
fn annee_du(j: Jour) -> i32 {
    j.iso()
        .get(..j.iso().len().saturating_sub(6))
        .and_then(|a| a.parse().ok())
        .unwrap_or(1970)
}

/// L'année d'une facture : celle de sa date, sinon celle de l'envoi.
pub fn annee(e: &Envoi) -> Option<i32> {
    Jour::depuis_iso(&e.date_document)
        .or(Jour::depuis_iso(&e.envoye_le))
        .map(annee_du)
}

/// Les années pour lesquelles un bilan existe, de la plus récente à la plus ancienne.
pub fn annees(envois: &[Envoi]) -> Vec<i32> {
    let mut v: Vec<i32> = envois
        .iter()
        .filter(|e| e.genre == Genre::Facture)
        .filter_map(annee)
        .collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    v
}

/// L'année dont le bilan est à proposer à l'accueil : l'année en cours à partir du
/// 15 décembre, l'année écoulée en janvier, aucune le reste du temps.
pub fn annee_a_proposer(aujourdhui: Jour) -> Option<i32> {
    let iso = aujourdhui.iso();
    let mois: u32 = iso.get(iso.len() - 5..iso.len() - 3)?.parse().ok()?;
    let jour: u32 = iso.get(iso.len() - 2..)?.parse().ok()?;
    let a = annee_du(aujourdhui);
    match (mois, jour) {
        (12, 15..) => Some(a),
        (1, _) => Some(a - 1),
        _ => None,
    }
}

/// Le bilan des factures de l'`annee` (devis exclus), client par client (même
/// adresse, sinon même nom) ; `None` sans aucune facture cette année-là.
pub fn bilan(envois: &[Envoi], annee: i32, aujourdhui: Jour) -> Option<Bilan> {
    // Les groupes : indices des factures de l'année, par client.
    let mut groupes: Vec<Vec<usize>> = Vec::new();
    for (i, e) in envois.iter().enumerate() {
        if e.genre != Genre::Facture || self::annee(e) != Some(annee) {
            continue;
        }
        match groupes.iter_mut().find(|g| envois[g[0]].meme_client(e)) {
            Some(g) => g.push(i),
            None => groupes.push(vec![i]),
        }
    }
    if groupes.is_empty() {
        return None;
    }
    let date = |e: &Envoi| Jour::depuis_iso(&e.date_document).or(Jour::depuis_iso(&e.envoye_le));
    let mut sans_montant = 0;
    let mut clients: Vec<Client> = groupes
        .into_iter()
        .map(|mut g| {
            g.sort_by(|&x, &y| {
                date(&envois[x])
                    .cmp(&date(&envois[y]))
                    .then_with(|| envois[x].envoye_le.cmp(&envois[y].envoye_le))
            });
            let derniere = g[g.len() - 1];
            let recente = &envois[derniere];
            let mut facture = 0.0;
            let mut regle = 0.0;
            let mut delais = Vec::new();
            let mut plus_ancienne: Option<(i64, String)> = None;
            for &i in &g {
                let e = &envois[i];
                match e.montant_connu() {
                    Some(m) => {
                        facture += m;
                        regle += if e.clos {
                            m - e.ecart_accepte().unwrap_or(0.0)
                        } else {
                            e.deja_recu()
                        };
                    }
                    None => sans_montant += 1,
                }
                if let Some(d) = e.delai_de_reglement() {
                    delais.push(d);
                }
                if !e.clos {
                    let attente = e.jours_depuis_envoi(aujourdhui);
                    if plus_ancienne.as_ref().is_none_or(|(j, _)| attente > *j) {
                        plus_ancienne = Some((attente, e.numero.trim().to_string()));
                    }
                }
            }
            let vigilance = match plus_ancienne {
                Some((jours, numero)) if jours >= ATTENTE_A_SURVEILLER => {
                    Some(Vigilance::Attente { numero, jours })
                }
                _ => s_allonge(&delais_du_client(envois, recente)).map(Vigilance::Ralentit),
            };
            let reglements = delais.len();
            Client {
                client: recente.client.trim().to_string(),
                a: recente.a.trim().to_string(),
                langue: recente.langue,
                factures: g.len(),
                facture: centime(facture),
                regle: centime(regle),
                en_attente: g.iter().filter(|&&i| !envois[i].clos).count(),
                delai_moyen: (reglements > 0).then(|| {
                    (delais.iter().sum::<i64>() as f64 / reglements as f64).round() as i64
                }),
                reglements,
                vigilance,
                derniere,
            }
        })
        .collect();
    clients.sort_by(|x, y| {
        y.facture
            .total_cmp(&x.facture)
            .then(y.factures.cmp(&x.factures))
            .then_with(|| x.client.to_lowercase().cmp(&y.client.to_lowercase()))
    });
    Some(Bilan {
        annee,
        clients,
        sans_montant,
    })
}

/// Tous les délais de règlement du client de `e` (toutes années), du plus ancien au
/// plus récent règlement.
fn delais_du_client(envois: &[Envoi], e: &Envoi) -> Vec<i64> {
    let mut v: Vec<(Jour, i64)> = envois
        .iter()
        .filter(|x| x.genre == Genre::Facture && x.meme_client(e))
        .filter_map(|x| Some((Jour::depuis_iso(&x.regle_le)?, x.delai_de_reglement()?)))
        .collect();
    v.sort_by_key(|p| p.0);
    v.into_iter().map(|p| p.1).collect()
}

/// Les phrases de la lettre de remerciement, dans une langue.
struct Mots {
    objet: &'static str,
    /// « Objet : », avec la ponctuation de la langue.
    objet_mot: &'static str,
    bonjour: &'static str,
    merci_n: &'static str,
    merci_1: &'static str,
    ponctuel: &'static str,
    plaisir: &'static str,
    voeux_decembre: &'static str,
    voeux_janvier: &'static str,
}

fn mots(l: Lang) -> Mots {
    match l {
        Lang::Fr => Mots {
            objet: "Merci pour cette année {annee}",
            objet_mot: "Objet :",
            bonjour: "Bonjour {client},",
            merci_n: "Au moment de tourner la page de {annee}, je tenais à vous remercier chaleureusement pour votre confiance : nous avons travaillé ensemble à {n} reprises cette année.",
            merci_1: "Au moment de tourner la page de {annee}, je tenais à vous remercier chaleureusement pour votre confiance.",
            ponctuel: "Merci aussi pour la ponctualité de vos règlements, toujours très appréciée.",
            plaisir: "C'est un plaisir de travailler avec vous, et je me réjouis de poursuivre notre collaboration en {suivante}.",
            voeux_decembre: "Je vous souhaite de très belles fêtes de fin d'année et une excellente année {suivante}.",
            voeux_janvier: "Je vous souhaite une excellente année {suivante}, pleine de réussites.",
        },
        Lang::En => Mots {
            objet: "Thank you for {annee}",
            objet_mot: "Subject:",
            bonjour: "Dear {client},",
            merci_n: "As we turn the page on {annee}, I wanted to thank you warmly for your trust: we worked together {n} times this year.",
            merci_1: "As we turn the page on {annee}, I wanted to thank you warmly for your trust.",
            ponctuel: "Thank you also for always paying so promptly — it is truly appreciated.",
            plaisir: "It is a pleasure working with you, and I look forward to continuing our collaboration in {suivante}.",
            voeux_decembre: "I wish you a wonderful holiday season and a very happy {suivante}.",
            voeux_janvier: "I wish you a very happy and successful {suivante}.",
        },
        Lang::Es => Mots {
            objet: "Gracias por este {annee}",
            objet_mot: "Asunto:",
            bonjour: "Hola, {client}:",
            merci_n: "Al cerrar {annee}, quería agradecerle de corazón su confianza: hemos trabajado juntos en {n} ocasiones este año.",
            merci_1: "Al cerrar {annee}, quería agradecerle de corazón su confianza.",
            ponctuel: "Gracias también por la puntualidad de sus pagos, siempre muy apreciada.",
            plaisir: "Es un placer trabajar con usted y espero seguir colaborando en {suivante}.",
            voeux_decembre: "Le deseo unas felices fiestas y un muy feliz {suivante}.",
            voeux_janvier: "Le deseo un {suivante} lleno de éxitos.",
        },
        Lang::De => Mots {
            objet: "Vielen Dank für das Jahr {annee}",
            objet_mot: "Betreff:",
            bonjour: "Guten Tag {client},",
            merci_n: "Zum Abschluss des Jahres {annee} möchte ich mich herzlich für Ihr Vertrauen bedanken: Wir haben in diesem Jahr {n} Mal zusammengearbeitet.",
            merci_1: "Zum Abschluss des Jahres {annee} möchte ich mich herzlich für Ihr Vertrauen bedanken.",
            ponctuel: "Vielen Dank auch für Ihre stets pünktlichen Zahlungen.",
            plaisir: "Die Zusammenarbeit mit Ihnen ist mir eine Freude, und ich freue mich darauf, sie {suivante} fortzusetzen.",
            voeux_decembre: "Ich wünsche Ihnen frohe Festtage und ein erfolgreiches Jahr {suivante}.",
            voeux_janvier: "Ich wünsche Ihnen ein erfolgreiches Jahr {suivante}.",
        },
        Lang::It => Mots {
            objet: "Grazie per questo {annee}",
            objet_mot: "Oggetto:",
            bonjour: "Gentile {client},",
            merci_n: "Nel chiudere il {annee}, desidero ringraziarLa di cuore per la fiducia: quest'anno abbiamo lavorato insieme {n} volte.",
            merci_1: "Nel chiudere il {annee}, desidero ringraziarLa di cuore per la fiducia.",
            ponctuel: "Grazie anche per la puntualità dei Suoi pagamenti, sempre molto apprezzata.",
            plaisir: "È un piacere lavorare con Lei e mi auguro di proseguire la nostra collaborazione nel {suivante}.",
            voeux_decembre: "Le auguro buone feste e un felice {suivante}.",
            voeux_janvier: "Le auguro un {suivante} ricco di successi.",
        },
        Lang::Pt => Mots {
            objet: "Obrigado por este {annee}",
            objet_mot: "Assunto:",
            bonjour: "Olá {client},",
            merci_n: "Ao encerrar {annee}, queria agradecer-lhe sinceramente a sua confiança: trabalhámos juntos {n} vezes este ano.",
            merci_1: "Ao encerrar {annee}, queria agradecer-lhe sinceramente a sua confiança.",
            ponctuel: "Obrigado também pela pontualidade dos seus pagamentos, sempre muito apreciada.",
            plaisir: "É um prazer trabalhar consigo e espero continuar a nossa colaboração em {suivante}.",
            voeux_decembre: "Desejo-lhe boas festas e um excelente {suivante}.",
            voeux_janvier: "Desejo-lhe um {suivante} cheio de sucessos.",
        },
    }
}

/// Les paragraphes du remerciement (sans salutation finale), et son objet.
fn paragraphes(c: &Client, annee: i32, aujourdhui: Jour) -> (String, Vec<String>) {
    let m = mots(c.langue);
    let suivante = (annee + 1).to_string();
    let annee_t = annee.to_string();
    let remplir = |s: &str| {
        s.replace("{annee}", &annee_t)
            .replace("{suivante}", &suivante)
            .replace("{n}", &c.factures.to_string())
    };
    let mut p = vec![m.bonjour.replace("{client}", c.client.trim())];
    p.push(remplir(if c.factures >= 2 {
        m.merci_n
    } else {
        m.merci_1
    }));
    let mut suite = String::new();
    if c.ponctuel() {
        suite.push_str(m.ponctuel);
        suite.push(' ');
    }
    suite.push_str(&remplir(m.plaisir));
    p.push(suite);
    // En décembre, les fêtes approchent ; en janvier, la nouvelle année a commencé.
    p.push(remplir(if annee_du(aujourdhui) <= annee {
        m.voeux_decembre
    } else {
        m.voeux_janvier
    }));
    (remplir(m.objet), p)
}

/// Le courriel de remerciement à un client fidèle, dans la langue de ses factures.
pub fn remerciement(c: &Client, annee: i32, signataire: &str, aujourdhui: Jour) -> Courriel {
    let (objet, p) = paragraphes(c, annee, aujourdhui);
    let mut corps = p.join("\n\n");
    corps.push_str("\n\n");
    corps.push_str(crate::relance::salut(c.langue));
    corps.push('\n');
    let signataire = signataire.trim();
    if !signataire.is_empty() {
        corps.push_str(signataire);
        corps.push('\n');
    }
    Courriel {
        a: c.a.clone(),
        objet,
        corps,
    }
}

/// La lettre de remerciement en texte balisé Varium (titre du document, source) :
/// expéditeur, date, destinataire, objet, corps et signature, dans la langue du
/// client.
pub fn lettre(c: &Client, annee: i32, signataire: &str, aujourdhui: Jour) -> (String, String) {
    let m = mots(c.langue);
    let (objet, p) = paragraphes(c, annee, aujourdhui);
    let signataire = signataire.trim();
    let mut s = String::new();
    if !signataire.is_empty() {
        s.push_str(&format!("**{}**\n\n", libre(signataire)));
    }
    s.push_str(&format!("-> {} ->\n\n", aujourdhui.en_lettres(c.langue)));
    s.push_str(&format!("**{}**\n\n", libre(&c.client)));
    s.push_str(&format!("**{}** {}\n\n", m.objet_mot, libre(&objet)));
    for x in &p {
        s.push_str(&libre(x));
        s.push_str("\n\n");
    }
    s.push_str(crate::relance::salut(c.langue));
    s.push('\n');
    if !signataire.is_empty() {
        s.push_str(&format!("\n-> {} ->\n", libre(signataire)));
    }
    (format!("{objet} — {}", c.client.trim()), s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jour(s: &str) -> Jour {
        Jour::depuis_iso(s).unwrap()
    }

    /// Une facture envoyée le `envoye`, réglée le `regle` (vide : en attente).
    fn facture(client: &str, numero: &str, montant: &str, envoye: &str, regle: &str) -> Envoi {
        Envoi {
            genre: Genre::Facture,
            numero: numero.into(),
            client: client.into(),
            a: format!("{}@exemple.fr", client.to_lowercase()),
            titre: format!("Facture {numero}"),
            montant: montant.into(),
            date_document: envoye.into(),
            envoye_le: envoye.into(),
            rappel_le: jour(envoye).plus(15).iso(),
            clos: !regle.is_empty(),
            regle_le: regle.into(),
            ..Envoi::default()
        }
    }

    fn suivi() -> Vec<Envoi> {
        vec![
            // Marc : trois factures, réglées vite.
            facture("Marc", "1", "1200", "2026-02-01", "2026-02-11"),
            facture("Marc", "4", "800", "2026-06-01", "2026-06-09"),
            facture("Marc", "7", "1000", "2026-10-01", "2026-10-13"),
            // Atelier : deux factures, réglées lentement.
            facture("Atelier", "2", "500", "2026-03-01", "2026-04-05"),
            facture("Atelier", "5", "700", "2026-07-01", "2026-08-10"),
            // Lise : une facture en attente depuis longtemps.
            facture("Lise", "6", "300", "2026-09-01", ""),
            // L'an dernier, et un devis : hors du bilan 2026.
            facture("Marc", "0", "999", "2025-12-01", "2025-12-20"),
            Envoi {
                genre: Genre::Devis,
                ..facture("Paul", "D1", "5000", "2026-05-01", "")
            },
        ]
    }

    #[test]
    fn quand_proposer_le_bilan() {
        assert_eq!(annee_a_proposer(jour("2026-12-14")), None);
        assert_eq!(annee_a_proposer(jour("2026-12-15")), Some(2026));
        assert_eq!(annee_a_proposer(jour("2026-12-31")), Some(2026));
        assert_eq!(annee_a_proposer(jour("2027-01-01")), Some(2026));
        assert_eq!(annee_a_proposer(jour("2027-01-31")), Some(2026));
        assert_eq!(annee_a_proposer(jour("2027-02-01")), None);
        assert_eq!(annee_a_proposer(jour("2026-07-14")), None);
    }

    #[test]
    fn bilan_par_client() {
        let envois = suivi();
        assert_eq!(annees(&envois), vec![2026, 2025]);
        let b = bilan(&envois, 2026, jour("2026-12-15")).unwrap();
        assert_eq!(b.factures(), 6);
        assert_eq!(b.facture(), 4500.0);
        assert_eq!(b.regle(), 4200.0);
        let noms: Vec<&str> = b.clients.iter().map(|c| c.client.as_str()).collect();
        assert_eq!(noms, ["Marc", "Atelier", "Lise"]);
        let marc = &b.clients[0];
        assert_eq!(
            (marc.factures, marc.facture, marc.regle),
            (3, 3000.0, 3000.0)
        );
        // 10, 8 et 12 jours : 10 en moyenne.
        assert_eq!(marc.delai_moyen, Some(10));
        assert!(marc.ponctuel());
        assert_eq!(b.clients[1].delai_moyen, Some(38));
        assert!(!b.clients[1].ponctuel());
        // Lise attend depuis le 1er septembre : à surveiller.
        let lise = &b.clients[2];
        assert_eq!(lise.du(), 300.0);
        assert_eq!(
            lise.vigilance,
            Some(Vigilance::Attente {
                numero: "6".into(),
                jours: 105
            })
        );
        assert_eq!(b.meilleur_payeur(), Some(0));
        assert_eq!(b.a_surveiller(), vec![2]);
        assert_eq!(b.fideles(), vec![0, 1]);
        assert_eq!(b.delai_moyen(), Some(21));
        // La facture la plus récente de Marc, pour le relevé de compte.
        assert_eq!(envois[marc.derniere].numero, "7");
        // Une année sans facture : pas de bilan.
        assert!(bilan(&envois, 2024, jour("2026-12-15")).is_none());
    }

    #[test]
    fn client_qui_ralentit_et_montants_partiels() {
        let mut envois = vec![
            facture("Zoé", "1", "100", "2026-01-05", "2026-01-15"),
            facture("Zoé", "2", "100", "2026-04-01", "2026-04-21"),
            facture("Zoé", "3", "100", "2026-08-01", "2026-09-05"),
            facture("Zoé", "4", "", "2026-11-01", "2026-11-10"),
        ];
        envois[3].montant.clear();
        let mut acompte = facture("Zoé", "5", "400", "2026-12-01", "");
        acompte.encaisser(150.0, jour("2026-12-05"), jour("2026-12-10"), false);
        envois.push(acompte);
        let b = bilan(&envois, 2026, jour("2026-12-15")).unwrap();
        assert_eq!(b.sans_montant, 1);
        let z = &b.clients[0];
        assert_eq!((z.facture, z.regle, z.du()), (700.0, 450.0, 250.0));
        assert_eq!(z.en_attente, 1);
        // 10 → 20 → 35 → 9 jours : le dernier règlement repart vite, pas d'alerte ;
        assert_eq!(z.vigilance, None);
        // sans lui, les délais s'allongent.
        envois.remove(3);
        let b = bilan(&envois, 2026, jour("2026-12-15")).unwrap();
        assert_eq!(
            b.clients[0].vigilance,
            Some(Vigilance::Ralentit([10, 20, 35]))
        );
        // Un seul client : pas de « meilleur payeur ».
        assert_eq!(b.meilleur_payeur(), None);
    }

    #[test]
    fn meme_client_par_adresse_sinon_par_nom() {
        let mut a = facture("Marc", "1", "100", "2026-03-01", "");
        let mut b = facture("M. Marc Petit", "2", "100", "2026-04-01", "");
        b.a = a.a.clone();
        let mut c = facture("marc", "3", "100", "2026-05-01", "");
        a.a.clear();
        c.a.clear();
        let bi = bilan(&[a, b, c], 2026, jour("2026-05-10")).unwrap();
        // a et c (même nom, sans adresse) ; b à part (adresse seule à comparer avec a
        // vide : le nom diffère).
        assert_eq!(bi.clients.len(), 2);
        assert_eq!(bi.factures(), 3);
    }

    #[test]
    fn remerciement_dans_la_langue_du_client() {
        let envois = suivi();
        let b = bilan(&envois, 2026, jour("2026-12-15")).unwrap();
        let marc = &b.clients[0];
        let c = remerciement(marc, 2026, "Jeanne Martin", jour("2026-12-15"));
        assert_eq!(c.a, "marc@exemple.fr");
        assert_eq!(c.objet, "Merci pour cette année 2026");
        assert!(c.corps.starts_with("Bonjour Marc,\n\n"));
        assert!(c.corps.contains("à 3 reprises cette année"));
        assert!(c.corps.contains("ponctualité"));
        assert!(
            c.corps
                .contains("fêtes de fin d'année et une excellente année 2027")
        );
        assert!(c.corps.ends_with("Bien cordialement,\nJeanne Martin\n"));
        // En janvier, les vœux pour l'année commencée ; Atelier règle lentement : pas
        // de remerciement pour la ponctualité.
        let c = remerciement(&b.clients[1], 2026, "", jour("2027-01-08"));
        assert!(
            c.corps
                .contains("excellente année 2027, pleine de réussites")
        );
        assert!(!c.corps.contains("ponctualité"));
        assert!(!c.corps.contains("fêtes"));
        // Les six langues : aucun gabarit oublié.
        for l in Lang::ALL {
            let mut x = marc.clone();
            x.langue = l;
            for j in ["2026-12-20", "2027-01-05"] {
                let c = remerciement(&x, 2026, "J. M.", jour(j));
                for t in [&c.objet, &c.corps] {
                    assert!(!t.contains('{'), "{l:?} : {t}");
                    assert!(t.contains("2026") || t.contains("2027"), "{l:?}");
                }
                assert!(c.corps.contains("Marc"));
                let (titre, src) = lettre(&x, 2026, "J. M.", jour(j));
                assert!(titre.ends_with("— Marc"));
                assert!(src.contains(&c.objet));
            }
        }
        let m = |l| {
            let mut x = marc.clone();
            x.langue = l;
            remerciement(&x, 2026, "", jour("2026-12-20")).objet
        };
        assert_eq!(m(Lang::En), "Thank you for 2026");
        assert_eq!(m(Lang::De), "Vielen Dank für das Jahr 2026");
    }

    #[test]
    fn lettre_protege_les_textes_du_client() {
        let mut x = bilan(&suivi(), 2026, jour("2026-12-15")).unwrap().clients[0].clone();
        x.client = "Marc {{piège}} | *gras*".into();
        let (_, src) = lettre(&x, 2026, "Moi_même", jour("2026-12-15"));
        assert!(src.contains("\\{{piège}}"), "{src}");
        assert!(src.contains("\\|"));
        assert!(src.contains("Moi\\_même"));
        // La ponctuation de chaque langue : « Objet : », mais « Betreff: ».
        assert!(src.contains("**Objet :** Merci pour cette année 2026"));
        x.langue = Lang::De;
        let (_, src) = lettre(&x, 2026, "", jour("2026-12-15"));
        assert!(src.contains("**Betreff:** Vielen Dank"), "{src}");
        assert!(src.contains("3 Mal"), "{src}");
    }
}
