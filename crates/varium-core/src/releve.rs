//! « Relevé de compte client » : depuis le suivi des relances, un clic produit le
//! relevé de toutes les factures d'un client — réglées avec leur date, en attente
//! avec leur ancienneté et les relances déjà faites, total facturé, déjà réglé et
//! reste à payer —, dans la langue de ses factures, prêt à joindre à une relance ou
//! à imprimer pour un rendez-vous.
//!
//! Tout est pur ici : la date du jour est passée en paramètre, et le relevé est un
//! document Varium ordinaire (texte balisé), que l'interface ouvre dans Documents.

use crate::lang::Lang;
use crate::relance::{Envoi, Genre, Jour};

/// Une facture du relevé.
#[derive(Debug, Clone, PartialEq)]
pub struct Ligne {
    /// Numéro (« 3 », « 2026-014 ») ; vide s'il n'a pas été trouvé.
    pub numero: String,
    /// Date de la facture, sinon celle de l'envoi.
    pub date: Option<Jour>,
    /// Montant, s'il est connu.
    pub montant: Option<f64>,
    /// Réglée ?
    pub reglee: bool,
    /// Date du règlement, si elle est connue.
    pub reglee_le: Option<Jour>,
    /// Jours écoulés depuis l'envoi (pour une facture en attente).
    pub attente: i64,
    /// Relances déjà faites.
    pub relances: u32,
    /// Déjà reçu en règlements partiels (facture en attente).
    pub deja: f64,
}

/// Le relevé de compte d'un client.
#[derive(Debug, Clone, PartialEq)]
pub struct Releve {
    /// Le client tel qu'on l'appelle (« Marc », « Atelier Dupuis »).
    pub client: String,
    /// Son adresse électronique.
    pub a: String,
    /// La langue du relevé : celle de la facture la plus récente.
    pub langue: Lang,
    /// Les factures, de la plus ancienne à la plus récente.
    pub lignes: Vec<Ligne>,
    /// Total des factures dont le montant est connu.
    pub facture: f64,
    /// Total déjà réglé.
    pub regle: f64,
}

impl Releve {
    /// Reste à payer (montants connus).
    pub fn du(&self) -> f64 {
        arrondi(self.facture - self.regle)
    }

    /// Factures encore en attente.
    pub fn en_attente(&self) -> usize {
        self.lignes.iter().filter(|l| !l.reglee).count()
    }

    /// Factures dont le montant n'a pas été trouvé (hors des totaux).
    pub fn sans_montant(&self) -> usize {
        self.lignes.iter().filter(|l| l.montant.is_none()).count()
    }
}

/// Arrondi au centime : les totaux de montants décimaux restent exacts à l'affichage.
fn arrondi(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

/// Le relevé de toutes les factures suivies du client de `e` (même adresse, sinon
/// même nom), réglées ou non ; `None` si ce client n'a aucune facture suivie (les
/// devis n'entrent pas dans un relevé de compte).
pub fn releve(envois: &[Envoi], e: &Envoi, aujourdhui: Jour) -> Option<Releve> {
    let mut factures: Vec<&Envoi> = envois
        .iter()
        .filter(|x| x.genre == Genre::Facture && (std::ptr::eq(*x, e) || x.meme_client(e)))
        .collect();
    if factures.is_empty() {
        return None;
    }
    let date = |x: &Envoi| Jour::depuis_iso(&x.date_document).or(Jour::depuis_iso(&x.envoye_le));
    factures.sort_by(|a, b| {
        date(a)
            .cmp(&date(b))
            .then_with(|| a.envoye_le.cmp(&b.envoye_le))
            .then_with(|| a.numero.cmp(&b.numero))
    });
    let recente = factures[factures.len() - 1];
    let lignes: Vec<Ligne> = factures
        .iter()
        .map(|x| Ligne {
            numero: x.numero.trim().to_string(),
            date: date(x),
            montant: crate::filters::parse_number(&x.montant).map(arrondi),
            reglee: x.clos,
            reglee_le: if x.clos {
                Jour::depuis_iso(&x.regle_le)
            } else {
                None
            },
            attente: x.jours_depuis_envoi(aujourdhui),
            relances: x.relances,
            deja: if x.clos { 0.0 } else { x.deja_recu() },
        })
        .collect();
    let somme = |f: &dyn Fn(&Ligne) -> bool| {
        arrondi(
            lignes
                .iter()
                .filter(|l| f(l))
                .filter_map(|l| l.montant)
                .sum(),
        )
    };
    // Les règlements partiels des factures en attente comptent dans le déjà réglé.
    let partiels = arrondi(
        lignes
            .iter()
            .filter(|l| !l.reglee && l.montant.is_some())
            .map(|l| l.deja)
            .sum(),
    );
    // Le nom et l'adresse les plus récents : un client peut changer d'adresse.
    let a = factures
        .iter()
        .rev()
        .map(|x| x.a.trim())
        .find(|a| !a.is_empty())
        .unwrap_or_default()
        .to_string();
    Some(Releve {
        client: recente.client.trim().to_string(),
        a,
        langue: recente.langue,
        facture: somme(&|_| true),
        regle: arrondi(somme(&|l| l.reglee) + partiels),
        lignes,
    })
}

/// Les mots du relevé dans une langue.
struct Mots {
    titre: &'static str,
    etabli: &'static str,
    client: &'static str,
    entetes: [&'static str; 4],
    reglee_le: &'static str,
    reglee: &'static str,
    attente: &'static str,
    relancee: &'static str,
    acompte: &'static str,
    total: &'static str,
    deja: &'static str,
    reste: &'static str,
    solde: &'static str,
    a_jour: &'static str,
    sans_montant: &'static str,
    numero: &'static str,
}

fn mots(l: Lang) -> Mots {
    match l {
        Lang::Fr => Mots {
            titre: "Relevé de compte",
            etabli: "Établi le {date}",
            client: "Client",
            entetes: ["Facture", "Date", "Montant", "État"],
            reglee_le: "Réglée le {date}",
            reglee: "Réglée",
            attente: "En attente depuis {n} jours",
            relancee: "relancée {n} fois",
            acompte: "{recu} déjà reçus, reste {reste}",
            total: "Total facturé",
            deja: "Déjà réglé",
            reste: "Reste à payer",
            solde: "Nous vous remercions de bien vouloir régler le solde de {montant} avant le {date}. Si votre paiement a été effectué entre-temps, merci de ne pas tenir compte de ce relevé.",
            a_jour: "Toutes vos factures sont réglées : merci de votre confiance.",
            sans_montant: "Montant non renseigné pour {n} facture(s), hors des totaux.",
            numero: "n°\u{a0}",
        },
        Lang::En => Mots {
            titre: "Statement of account",
            etabli: "Issued on {date}",
            client: "Customer",
            entetes: ["Invoice", "Date", "Amount", "Status"],
            reglee_le: "Paid on {date}",
            reglee: "Paid",
            attente: "Outstanding for {n} days",
            relancee: "reminded {n} time(s)",
            acompte: "{recu} already received, {reste} remaining",
            total: "Total invoiced",
            deja: "Already paid",
            reste: "Balance due",
            solde: "We would be grateful if you could settle the balance of {montant} by {date}. If you have already paid, please disregard this statement.",
            a_jour: "All your invoices are paid: thank you for your trust.",
            sans_montant: "Amount not available for {n} invoice(s), not included in the totals.",
            numero: "no. ",
        },
        Lang::Es => Mots {
            titre: "Extracto de cuenta",
            etabli: "Emitido el {date}",
            client: "Cliente",
            entetes: ["Factura", "Fecha", "Importe", "Estado"],
            reglee_le: "Pagada el {date}",
            reglee: "Pagada",
            attente: "Pendiente desde hace {n} días",
            relancee: "recordada {n} vez/veces",
            acompte: "{recu} ya recibidos, quedan {reste}",
            total: "Total facturado",
            deja: "Ya pagado",
            reste: "Saldo pendiente",
            solde: "Le agradeceríamos que abonara el saldo de {montant} antes del {date}. Si ya ha realizado el pago, no tenga en cuenta este extracto.",
            a_jour: "Todas sus facturas están pagadas: gracias por su confianza.",
            sans_montant: "Importe no indicado en {n} factura(s), fuera de los totales.",
            numero: "n.º ",
        },
        Lang::De => Mots {
            titre: "Kontoauszug",
            etabli: "Erstellt am {date}",
            client: "Kunde",
            entetes: ["Rechnung", "Datum", "Betrag", "Status"],
            reglee_le: "Bezahlt am {date}",
            reglee: "Bezahlt",
            attente: "Offen seit {n} Tagen",
            relancee: "{n}× erinnert",
            acompte: "{recu} bereits erhalten, noch {reste} offen",
            total: "Insgesamt berechnet",
            deja: "Bereits bezahlt",
            reste: "Offener Betrag",
            solde: "Wir bitten Sie, den offenen Betrag von {montant} bis zum {date} zu begleichen. Sollten Sie bereits gezahlt haben, betrachten Sie diesen Auszug bitte als gegenstandslos.",
            a_jour: "Alle Ihre Rechnungen sind bezahlt: vielen Dank für Ihr Vertrauen.",
            sans_montant: "Betrag bei {n} Rechnung(en) nicht angegeben, nicht in den Summen enthalten.",
            numero: "Nr. ",
        },
        Lang::It => Mots {
            titre: "Estratto conto",
            etabli: "Emesso il {date}",
            client: "Cliente",
            entetes: ["Fattura", "Data", "Importo", "Stato"],
            reglee_le: "Pagata il {date}",
            reglee: "Pagata",
            attente: "In sospeso da {n} giorni",
            relancee: "sollecitata {n} volta/e",
            acompte: "{recu} già ricevuti, restano {reste}",
            total: "Totale fatturato",
            deja: "Già pagato",
            reste: "Saldo da pagare",
            solde: "Vi preghiamo di saldare l'importo di {montant} entro il {date}. Se il pagamento è già stato effettuato, non tenete conto di questo estratto.",
            a_jour: "Tutte le vostre fatture sono pagate: grazie per la fiducia.",
            sans_montant: "Importo non indicato per {n} fattura/e, escluso dai totali.",
            numero: "n. ",
        },
        Lang::Pt => Mots {
            titre: "Extrato de conta",
            etabli: "Emitido em {date}",
            client: "Cliente",
            entetes: ["Fatura", "Data", "Montante", "Estado"],
            reglee_le: "Paga em {date}",
            reglee: "Paga",
            attente: "Pendente há {n} dias",
            relancee: "lembrada {n} vez(es)",
            acompte: "{recu} já recebidos, faltam {reste}",
            total: "Total faturado",
            deja: "Já pago",
            reste: "Saldo em dívida",
            solde: "Agradecemos que regularize o saldo de {montant} até {date}. Se o pagamento já foi efetuado, não tenha em conta este extrato.",
            a_jour: "Todas as suas faturas estão pagas: obrigado pela sua confiança.",
            sans_montant: "Montante não indicado em {n} fatura(s), fora dos totais.",
            numero: "n.º ",
        },
    }
}

/// Un texte libre (nom du client, numéro, signataire) au fil d'une ligne ou dans une
/// cellule : ni champ `{{…}}`, ni séparateur de colonne `|`, ni marque d'emphase, ni
/// retour à la ligne.
pub(crate) fn libre(s: &str) -> String {
    let mut t = String::with_capacity(s.len());
    for c in s.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if matches!(c, '*' | '_' | '~' | '|') {
            t.push('\\');
        }
        t.push(c);
    }
    crate::parse::escape_text(&t)
}

impl Releve {
    /// Le titre du document : « Relevé de compte — Marc ».
    pub fn titre(&self) -> String {
        format!("{} — {}", mots(self.langue).titre, self.client.trim())
    }

    /// Le relevé en texte balisé Varium, dans la langue du client : en-tête (auteur,
    /// titre, date, client), tableau des factures, totaux, puis une phrase qui demande
    /// le solde (avec une date limite à huit jours) ou remercie si tout est réglé.
    pub fn source(&self, signataire: &str, aujourdhui: Jour) -> String {
        let m = mots(self.langue);
        let l = self.langue;
        let argent = |n: f64| crate::lang::with_lang(l, || crate::filters::format_money(n, "EUR"));
        let date = |j: Option<Jour>| j.map(|j| j.en_lettres(l)).unwrap_or_default();
        let mut s = String::new();
        let signataire = signataire.trim();
        if !signataire.is_empty() {
            s.push_str(&format!("**{}**\n\n", libre(signataire)));
        }
        s.push_str(&format!("# {}\n\n", m.titre));
        s.push_str(&format!(
            "{}\n\n",
            m.etabli.replace("{date}", &aujourdhui.en_lettres(l))
        ));
        s.push_str(&format!("**{} :** {}", m.client, libre(&self.client)));
        if !self.a.is_empty() {
            s.push_str(&format!(" ({})", libre(&self.a)));
        }
        s.push_str("\n\n");
        let [f, d, mo, et] = m.entetes;
        s.push_str(&format!(
            "| {f} | {d} | {mo} | {et} |\n|---|---|---:|---|\n"
        ));
        for x in &self.lignes {
            let numero = if x.numero.is_empty() {
                "—".to_string()
            } else {
                format!("{}{}", m.numero, libre(&x.numero))
            };
            let montant = x.montant.map_or("—".to_string(), argent);
            let etat = if x.reglee {
                match x.reglee_le {
                    Some(j) => m.reglee_le.replace("{date}", &j.en_lettres(l)),
                    None => m.reglee.to_string(),
                }
            } else {
                let mut e = m.attente.replace("{n}", &x.attente.to_string());
                if x.relances > 0 {
                    e.push_str(&format!(
                        " ({})",
                        m.relancee.replace("{n}", &x.relances.to_string())
                    ));
                }
                if let Some(t) = x.montant.filter(|_| x.deja >= 0.005) {
                    e.push_str(" — ");
                    e.push_str(
                        &m.acompte
                            .replace("{recu}", &argent(x.deja))
                            .replace("{reste}", &argent(arrondi((t - x.deja).max(0.0)))),
                    );
                }
                e
            };
            s.push_str(&format!(
                "| {numero} | {} | {montant} | {etat} |\n",
                date(x.date)
            ));
        }
        s.push('\n');
        s.push_str(&format!("{} : {}\n\n", m.total, argent(self.facture)));
        s.push_str(&format!("{} : {}\n\n", m.deja, argent(self.regle)));
        s.push_str(&format!("**{} : {}**\n\n", m.reste, argent(self.du())));
        let n = self.sans_montant();
        if n > 0 {
            s.push_str(&format!(
                "*{}*\n\n",
                m.sans_montant.replace("{n}", &n.to_string())
            ));
        }
        if self.du() > 0.0 {
            let limite = aujourdhui
                .plus(crate::relance::DELAI_REGLEMENT)
                .en_lettres(l);
            s.push_str(
                &m.solde
                    .replace("{montant}", &argent(self.du()))
                    .replace("{date}", &limite),
            );
            s.push('\n');
        } else if self.en_attente() == 0 {
            s.push_str(m.a_jour);
            s.push('\n');
        }
        if !signataire.is_empty() {
            s.push_str(&format!("\n-> {} ->\n", libre(signataire)));
        }
        s
    }
}

/// « Relevé qui part tout seul » : le relevé à joindre à la relance de `e` quand son
/// client a au moins deux factures en attente (il voit d'un coup tout ce qu'il doit et
/// règle en une seule fois) ; `None` pour un devis, une affaire close ou une seule
/// facture en attente.
pub fn a_joindre(envois: &[Envoi], e: &Envoi, aujourdhui: Jour) -> Option<Releve> {
    if e.genre != Genre::Facture || e.clos {
        return None;
    }
    releve(envois, e, aujourdhui).filter(|r| r.en_attente() >= 2)
}

impl Releve {
    /// La phrase qui annonce le relevé joint, dans la langue `l` du courriel :
    /// « Vous trouverez également ci-joint le relevé de votre compte : 3 factures
    /// restent en attente, pour 1 730,10 € au total. Vous pouvez ainsi tout régler en
    /// une seule fois. »
    pub fn phrase_jointe(&self, l: Lang) -> String {
        let n = self.en_attente();
        let du = self.du();
        let montant = (du > 0.0)
            .then(|| crate::lang::with_lang(l, || crate::filters::format_money(du, "EUR")));
        match (l, montant) {
            (Lang::Fr, Some(m)) => format!(
                "Vous trouverez également ci-joint le relevé de votre compte : {n} factures restent en attente, pour {m} au total. Vous pouvez ainsi tout régler en une seule fois."
            ),
            (Lang::Fr, None) => format!(
                "Vous trouverez également ci-joint le relevé de votre compte : {n} factures restent en attente. Vous pouvez ainsi tout régler en une seule fois."
            ),
            (Lang::En, Some(m)) => format!(
                "Please also find attached a statement of your account: {n} invoices are still outstanding, for a total of {m}, so that you can settle everything in a single payment."
            ),
            (Lang::En, None) => format!(
                "Please also find attached a statement of your account: {n} invoices are still outstanding, so that you can settle everything in a single payment."
            ),
            (Lang::Es, Some(m)) => format!(
                "Adjuntamos también el extracto de su cuenta: {n} facturas siguen pendientes, por un total de {m}. Así podrá abonarlo todo en un solo pago."
            ),
            (Lang::Es, None) => format!(
                "Adjuntamos también el extracto de su cuenta: {n} facturas siguen pendientes. Así podrá abonarlo todo en un solo pago."
            ),
            (Lang::De, Some(m)) => format!(
                "Anbei erhalten Sie außerdem einen Auszug Ihres Kontos: {n} Rechnungen sind noch offen, insgesamt {m}. So können Sie alles mit einer einzigen Zahlung begleichen."
            ),
            (Lang::De, None) => format!(
                "Anbei erhalten Sie außerdem einen Auszug Ihres Kontos: {n} Rechnungen sind noch offen. So können Sie alles mit einer einzigen Zahlung begleichen."
            ),
            (Lang::It, Some(m)) => format!(
                "In allegato trovate anche l'estratto del vostro conto: {n} fatture risultano ancora in sospeso, per un totale di {m}. Potrete così saldare tutto con un unico pagamento."
            ),
            (Lang::It, None) => format!(
                "In allegato trovate anche l'estratto del vostro conto: {n} fatture risultano ancora in sospeso. Potrete così saldare tutto con un unico pagamento."
            ),
            (Lang::Pt, Some(m)) => format!(
                "Junto enviamos também o extrato da sua conta: {n} faturas continuam pendentes, num total de {m}. Assim, pode regularizar tudo num único pagamento."
            ),
            (Lang::Pt, None) => format!(
                "Junto enviamos também o extrato da sua conta: {n} faturas continuam pendentes. Assim, pode regularizar tudo num único pagamento."
            ),
        }
    }

    /// Ajoute au courriel de relance la phrase qui annonce le relevé joint, juste avant
    /// la formule de politesse (à la fin si elle a été retirée) ; sans effet si la
    /// phrase y est déjà.
    pub fn annoncer(&self, c: &mut crate::envoi::Courriel, l: Lang) {
        let phrase = self.phrase_jointe(l);
        if c.corps.contains(&phrase) {
            return;
        }
        let salut = format!("\n\n{}", crate::relance::salut(l));
        match c.corps.rfind(&salut) {
            Some(i) => c.corps.insert_str(i, &format!("\n\n{phrase}")),
            None => {
                let fin = c.corps.trim_end().len();
                c.corps.truncate(fin);
                c.corps.push_str(&format!("\n\n{phrase}\n"));
            }
        }
    }

    /// Le nom du PDF joint, sans accents ni espaces :
    /// « Releve-de-compte-Marc-2026-12-14.pdf ».
    pub fn nom_de_fichier(&self, aujourdhui: Jour) -> String {
        crate::envoi::nom_de_fichier(
            &format!(
                "{} {} {}",
                mots(self.langue).titre,
                self.client.trim(),
                aujourdhui.iso()
            ),
            "pdf",
        )
    }
}

/// « Un seul virement, une seule ligne » : ce que règle le montant reçu pour une
/// facture dont le client en a d'autres en attente.
#[derive(Debug, Clone, PartialEq)]
pub enum Reglement {
    /// Le montant est celui de la facture elle-même.
    Seule,
    /// Le montant solde plusieurs factures en attente du client (indices dans la
    /// liste suivie, de la plus ancienne à la plus récente, la facture choisie
    /// comprise).
    Plusieurs(Vec<usize>),
    /// Aucune combinaison des factures en attente ne fait ce montant.
    Inconnu,
}

/// Au-delà, on ne cherche plus de combinaison exacte (2^14 essais au plus).
const MAX_COMBINAISONS: usize = 14;

/// Montant en centimes, pour comparer sans erreur d'arrondi.
fn centimes(n: f64) -> i64 {
    (n * 100.0).round() as i64
}

/// Lit un montant tapé à la main : « 1 730,10 € », « 1.730,10 », « 1,730.10 »,
/// « EUR 1730.1 ». `None` s'il n'y a pas de nombre positif.
pub fn montant_saisi(s: &str) -> Option<f64> {
    let s: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .collect();
    // Le dernier séparateur est la virgule décimale ; les autres groupent les milliers.
    let s = match (s.rfind(','), s.rfind('.')) {
        (Some(v), Some(p)) if v > p => s.replace('.', ""),
        (Some(_), Some(_)) => s.replace(',', ""),
        _ => s,
    };
    // Une virgule seule reste décimale (« 1,5 », et même « 1,730 ») : c'est l'usage
    // des six langues de Varium, sauf l'anglais où l'on tape rarement un séparateur.
    crate::filters::parse_number(&s).filter(|n| *n > 0.0)
}

/// Ce que règle `recu` pour la facture `envois[i]` : elle seule, plusieurs factures
/// en attente du même client (tout le solde, les plus anciennes d'abord, ou la seule
/// combinaison exacte qui la comprend), ou rien de reconnaissable. Les factures sans
/// montant connu n'entrent dans aucune combinaison.
pub fn reglement_recu(envois: &[Envoi], i: usize, recu: f64) -> Reglement {
    let Some(e) = envois.get(i) else {
        return Reglement::Inconnu;
    };
    let recu = centimes(recu);
    // Ce qui reste dû : une facture déjà payée en partie ne compte que pour son reste.
    let montant = |x: &Envoi| x.reste_du().map(centimes);
    if e.genre != Genre::Facture || recu <= 0 {
        return Reglement::Inconnu;
    }
    if montant(e) == Some(recu) {
        return Reglement::Seule;
    }
    let Some(m) = montant(e) else {
        return Reglement::Inconnu;
    };
    // Les factures en attente du client, avec montant, de la plus ancienne à la plus
    // récente ; celle choisie comprise.
    let date = |x: &Envoi| Jour::depuis_iso(&x.date_document).or(Jour::depuis_iso(&x.envoye_le));
    let mut attente: Vec<(usize, i64)> = envois
        .iter()
        .enumerate()
        .filter(|(j, x)| *j == i || (x.genre == Genre::Facture && !x.clos && x.meme_client(e)))
        .filter_map(|(j, x)| montant(x).filter(|m| *m > 0).map(|m| (j, m)))
        .collect();
    attente.sort_by(|a, b| {
        date(&envois[a.0])
            .cmp(&date(&envois[b.0]))
            .then_with(|| envois[a.0].envoye_le.cmp(&envois[b.0].envoye_le))
            .then_with(|| a.0.cmp(&b.0))
    });
    if attente.len() < 2 || m <= 0 {
        return Reglement::Inconnu;
    }
    let liste = |v: &[(usize, i64)]| Reglement::Plusieurs(v.iter().map(|x| x.0).collect());
    // Tout le solde.
    if attente.iter().map(|x| x.1).sum::<i64>() == recu {
        return liste(&attente);
    }
    // Les plus anciennes d'abord, jusqu'à la facture choisie au moins.
    let pos = attente.iter().position(|x| x.0 == i).unwrap_or(0);
    let mut cumul = 0;
    for (n, x) in attente.iter().enumerate() {
        cumul += x.1;
        if cumul == recu && n >= pos && n >= 1 {
            return liste(&attente[..=n]);
        }
        if cumul > recu {
            break;
        }
    }
    // Sinon la seule combinaison exacte qui comprend la facture choisie : s'il y en a
    // deux, on ne devine pas.
    if attente.len() > MAX_COMBINAISONS {
        return Reglement::Inconnu;
    }
    let mut trouve: Option<u32> = None;
    for masque in 1u32..(1 << attente.len()) {
        if masque & (1 << pos) == 0 || masque.count_ones() < 2 {
            continue;
        }
        let somme: i64 = (0..attente.len())
            .filter(|b| masque & (1 << b) != 0)
            .map(|b| attente[b].1)
            .sum();
        if somme == recu {
            if trouve.is_some() {
                return Reglement::Inconnu;
            }
            trouve = Some(masque);
        }
    }
    match trouve {
        Some(masque) => Reglement::Plusieurs(
            (0..attente.len())
                .filter(|b| masque & (1 << b) != 0)
                .map(|b| attente[b].0)
                .collect(),
        ),
        None => Reglement::Inconnu,
    }
}

/// « Le virement qui ne tombe pas juste » : un montant reçu inférieur à ce qui reste
/// dû sur une facture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Manque {
    /// Ce qui resterait dû après ce virement.
    pub reste: f64,
    /// Un petit écart (frais bancaires, arrondi, petit escompte) : « Écart accepté »
    /// est proposé d'abord ; sinon « Règlement partiel ».
    pub petit: bool,
}

/// Au plus, un petit écart : 1 € en toutes circonstances, sinon 3 % du reste dû
/// dans la limite de 25 €.
const PETIT_ECART_FIXE: f64 = 1.0;
const PETIT_ECART_TAUX: f64 = 0.03;
const PETIT_ECART_MAX: f64 = 25.0;

/// Le montant `recu` pour la facture `e` est-il inférieur à son reste dû ? `None`
/// pour un devis, un montant inconnu, ou un virement qui couvre la facture.
pub fn manque(e: &Envoi, recu: f64) -> Option<Manque> {
    if e.genre != Genre::Facture || !recu.is_finite() || recu <= 0.0 {
        return None;
    }
    let du = e.reste_du()?;
    let ecart = centimes(du) - centimes(recu);
    if ecart <= 0 {
        return None;
    }
    let ecart = ecart as f64 / 100.0;
    let petit = ecart <= PETIT_ECART_FIXE
        || (ecart <= PETIT_ECART_MAX && ecart <= du * PETIT_ECART_TAUX + 0.005);
    Some(Manque {
        reste: ecart,
        petit,
    })
}

/// Ce que `recu` dépasse le reste dû de la facture `e` (trop-perçu), s'il le dépasse.
pub fn trop_percu(e: &Envoi, recu: f64) -> Option<f64> {
    let du = e.reste_du()?;
    let exces = centimes(recu) - centimes(du);
    (e.genre == Genre::Facture && recu.is_finite() && exces > 0).then(|| exces as f64 / 100.0)
}

/// Le solde de toutes les factures en attente du client de `envois[i]` (montants
/// connus), s'il en a au moins deux ; sinon `None`.
pub fn solde_en_attente(envois: &[Envoi], i: usize) -> Option<f64> {
    let e = envois.get(i)?;
    if e.genre != Genre::Facture || e.clos {
        return None;
    }
    let montants: Vec<f64> = envois
        .iter()
        .enumerate()
        .filter(|(j, x)| *j == i || (x.genre == Genre::Facture && !x.clos && x.meme_client(e)))
        .filter_map(|(_, x)| x.reste_du())
        .collect();
    (montants.len() >= 2).then(|| arrondi(montants.iter().sum()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jour(s: &str) -> Jour {
        Jour::depuis_iso(s).unwrap()
    }

    fn facture(client: &str, a: &str, numero: &str, montant: &str, envoye: &str) -> Envoi {
        Envoi {
            genre: Genre::Facture,
            numero: numero.into(),
            client: client.into(),
            a: a.into(),
            titre: format!("Facture {numero}"),
            montant: montant.into(),
            date_document: envoye.into(),
            envoye_le: envoye.into(),
            rappel_le: jour(envoye).plus(15).iso(),
            ..Envoi::default()
        }
    }

    fn exemple() -> Vec<Envoi> {
        let mut v = vec![
            facture("Marc", "marc@exemple.fr", "5", "450", "2026-11-02"),
            facture("Marc", "marc@exemple.fr", "3", "1200", "2026-10-01"),
            facture("Léa", "lea@exemple.fr", "4", "99", "2026-10-15"),
            facture("Marc", "marc@exemple.fr", "7", "80.10", "2026-12-01"),
        ];
        v[1].regler(jour("2026-10-31"));
        v[0].relancee(jour("2026-11-20"));
        // Un devis du même client n'entre pas dans le relevé.
        let mut d = facture("Marc", "marc@exemple.fr", "9", "5000", "2026-12-05");
        d.genre = Genre::Devis;
        v.push(d);
        v
    }

    #[test]
    fn toutes_les_factures_du_client_dans_l_ordre() {
        let v = exemple();
        let r = releve(&v, &v[3], jour("2026-12-14")).unwrap();
        assert_eq!(r.client, "Marc");
        assert_eq!(r.a, "marc@exemple.fr");
        let n: Vec<&str> = r.lignes.iter().map(|l| l.numero.as_str()).collect();
        assert_eq!(n, ["3", "5", "7"]);
        assert!(r.lignes[0].reglee);
        assert_eq!(r.lignes[0].reglee_le, Some(jour("2026-10-31")));
        assert_eq!(r.lignes[1].attente, 42);
        assert_eq!(r.lignes[1].relances, 1);
        assert_eq!(r.facture, 1730.10);
        assert_eq!(r.regle, 1200.0);
        assert_eq!(r.du(), 530.10);
        assert_eq!(r.en_attente(), 2);
        // Léa n'a qu'une facture ; un devis seul ne fait pas de relevé.
        assert_eq!(
            releve(&v, &v[2], jour("2026-12-14")).unwrap().lignes.len(),
            1
        );
        let devis = &v[4];
        let mut seul = devis.clone();
        seul.a = "autre@exemple.fr".into();
        seul.client = "Autre".into();
        assert!(releve(std::slice::from_ref(&seul), &seul, jour("2026-12-14")).is_none());
    }

    #[test]
    fn meme_nom_sans_adresse() {
        let mut v = exemple();
        v.push(facture("marc", "", "8", "10", "2026-12-10"));
        // Un homonyme à une autre adresse.
        v.push(facture("Marc", "marc@autre.fr", "1", "70", "2026-12-11"));
        // Sans adresse, le même nom suffit ; l'adresse la plus récente connue est gardée.
        let r = releve(&v, &v[5], jour("2026-12-14")).unwrap();
        assert_eq!(r.lignes.len(), 5);
        assert_eq!(r.a, "marc@autre.fr");
        // Avec une adresse : la même adresse, ou le même nom sans adresse — pas
        // l'homonyme écrit ailleurs.
        let r = releve(&v, &v[0], jour("2026-12-14")).unwrap();
        let n: Vec<&str> = r.lignes.iter().map(|l| l.numero.as_str()).collect();
        assert_eq!(n, ["3", "5", "7", "8"]);
        let r = releve(&v, &v[6], jour("2026-12-14")).unwrap();
        assert_eq!(r.lignes.len(), 2, "sa facture et celle sans adresse");
    }

    #[test]
    fn document_en_francais() {
        let v = exemple();
        let r = releve(&v, &v[0], jour("2026-12-14")).unwrap();
        assert_eq!(r.titre(), "Relevé de compte — Marc");
        let s = r.source("Atelier Dupuis", jour("2026-12-14"));
        assert!(
            s.starts_with(
                "**Atelier Dupuis**\n\n# Relevé de compte\n\nÉtabli le 14 décembre 2026\n"
            ),
            "{s}"
        );
        assert!(s.contains("**Client :** Marc (marc@exemple.fr)"), "{s}");
        assert!(s.contains("| Facture | Date | Montant | État |\n|---|---|---:|---|\n"));
        assert!(s.contains("| n°\u{a0}3 | 1er octobre 2026 |"), "{s}");
        assert!(s.contains("| Réglée le 31 octobre 2026 |"), "{s}");
        assert!(
            s.contains("| En attente depuis 42 jours (relancée 1 fois) |"),
            "{s}"
        );
        assert!(s.contains("**Reste à payer : 530,10"), "{s}");
        assert!(s.contains("avant le 22 décembre 2026"), "{s}");
        assert!(!s.contains("5000") && !s.contains("5 000"), "{s}");
        // Le document se lit sans champ ni erreur.
        assert!(crate::parse::variables(&s).is_empty(), "{s}");
    }

    #[test]
    fn tout_regle_et_montant_inconnu() {
        let mut v = vec![
            facture("Marc", "marc@exemple.fr", "", "", "2026-10-01"),
            facture("Marc", "marc@exemple.fr", "2", "100", "2026-11-01"),
        ];
        v[0].regler(jour("2026-10-20"));
        v[1].clos = true; // réglée avant que la date soit retenue
        let r = releve(&v, &v[1], jour("2026-12-14")).unwrap();
        assert_eq!(r.du(), 0.0);
        assert_eq!(r.sans_montant(), 1);
        let s = r.source("", jour("2026-12-14"));
        assert!(s.starts_with("# Relevé de compte"), "{s}");
        assert!(
            s.contains("| — | 1er octobre 2026 | — | Réglée le 20 octobre 2026 |"),
            "{s}"
        );
        assert!(s.contains("| Réglée |"), "{s}");
        assert!(s.contains("Montant non renseigné pour 1 facture(s)"), "{s}");
        assert!(s.contains("Toutes vos factures sont réglées"), "{s}");
        assert!(!s.contains("avant le"), "{s}");
    }

    #[test]
    fn six_langues_et_textes_proteges() {
        for l in Lang::ALL {
            let mut v = exemple();
            for e in &mut v {
                e.langue = l;
            }
            let r = releve(&v, &v[0], jour("2026-12-14")).unwrap();
            let s = r.source("Moi", jour("2026-12-14"));
            assert!(s.contains("530,10") || s.contains("530.10"), "{l:?} {s}");
            assert_eq!(s.matches("\n|").count(), 5, "{l:?} {s}");
        }
        // Un nom piégé ne devient ni champ, ni colonne, ni titre.
        let mut v = vec![facture("# {{x}} | y", "", "A|1", "10", "2026-12-01")];
        v[0].client = "# {{x}} | y".into();
        let r = releve(&v, &v[0], jour("2026-12-14")).unwrap();
        let s = r.source("- {{moi}}", jour("2026-12-14"));
        assert!(crate::parse::variables(&s).is_empty(), "{s}");
        assert!(s.contains("| n°\u{a0}A\\|1 |"), "{s}");
        assert!(!s.contains("\n# {{"), "{s}");
    }

    #[test]
    fn montants_decimaux_exacts() {
        let v: Vec<Envoi> = (1..=10)
            .map(|i| facture("Marc", "m@x.fr", &i.to_string(), "0,10", "2026-12-01"))
            .collect();
        let r = releve(&v, &v[0], jour("2026-12-14")).unwrap();
        assert_eq!(r.facture, 1.0);
        assert_eq!(r.du(), 1.0);
    }

    #[test]
    fn releve_joint_seulement_avec_deux_factures_en_attente() {
        let v = exemple();
        let j = jour("2026-12-14");
        let r = a_joindre(&v, &v[0], j).expect("Marc a deux factures en attente");
        assert_eq!(r.en_attente(), 2);
        // Une seule facture en attente, un devis, une facture réglée : rien à joindre.
        assert!(a_joindre(&v, &v[2], j).is_none(), "Léa n'a qu'une facture");
        assert!(a_joindre(&v, &v[4], j).is_none(), "un devis");
        assert!(a_joindre(&v, &v[1], j).is_none(), "une facture réglée");
        let mut v2 = v.clone();
        v2[3].regler(j);
        assert!(
            a_joindre(&v2, &v2[0], j).is_none(),
            "plus qu'une en attente"
        );
    }

    #[test]
    fn phrase_jointe_dans_les_six_langues() {
        let v = exemple();
        let r = a_joindre(&v, &v[0], jour("2026-12-14")).unwrap();
        let fr = r.phrase_jointe(Lang::Fr);
        assert!(fr.contains("ci-joint le relevé"), "{fr}");
        assert!(fr.contains("2 factures restent en attente"), "{fr}");
        assert!(fr.contains("530,10"), "{fr}");
        assert!(fr.contains("en une seule fois"), "{fr}");
        for (l, mot) in [
            (Lang::En, "statement"),
            (Lang::Es, "extracto"),
            (Lang::De, "Auszug"),
            (Lang::It, "estratto"),
            (Lang::Pt, "extrato"),
        ] {
            let p = r.phrase_jointe(l);
            assert!(p.contains(mot) && p.contains(" 2 "), "{l:?} : {p}");
            assert!(p.contains("530"), "{l:?} : {p}");
        }
        // Montants inconnus : la phrase se passe du total.
        let mut sans = r.clone();
        for l in &mut sans.lignes {
            l.montant = None;
        }
        sans.facture = 0.0;
        sans.regle = 0.0;
        let p = sans.phrase_jointe(Lang::Fr);
        assert!(!p.contains("au total") && p.contains("2 factures"), "{p}");
    }

    #[test]
    fn annonce_avant_la_formule_de_politesse() {
        let v = exemple();
        let j = jour("2026-12-14");
        let r = a_joindre(&v, &v[0], j).unwrap();
        let mut c = crate::relance::courriel(&v[0], crate::relance::Ton::Ferme, "Max", j);
        r.annoncer(&mut c, Lang::Fr);
        let phrase = r.phrase_jointe(Lang::Fr);
        let i = c.corps.find(&phrase).expect("phrase ajoutée");
        let k = c.corps.find("Bien cordialement,").unwrap();
        assert!(i < k, "{}", c.corps);
        assert!(c.corps.trim_end().ends_with("Max"), "{}", c.corps);
        // Deux fois de suite : une seule annonce.
        r.annoncer(&mut c, Lang::Fr);
        assert_eq!(c.corps.matches(&phrase).count(), 1);
        // Formule de politesse retirée par l'utilisateur : la phrase va à la fin.
        let mut c2 = crate::envoi::Courriel {
            a: String::new(),
            objet: "Relance".into(),
            corps: "Bonjour,\n\nMerci.\n\n".into(),
        };
        r.annoncer(&mut c2, Lang::Fr);
        assert!(
            c2.corps.ends_with(&format!("Merci.\n\n{phrase}\n")),
            "{}",
            c2.corps
        );
    }

    #[test]
    fn nom_du_pdf_joint() {
        let v = exemple();
        let j = jour("2026-12-14");
        let r = a_joindre(&v, &v[0], j).unwrap();
        assert_eq!(r.nom_de_fichier(j), "Releve-de-compte-Marc-2026-12-14.pdf");
    }
    #[test]
    fn montants_tapes_a_la_main() {
        assert_eq!(montant_saisi("1 730,10 €"), Some(1730.1));
        assert_eq!(montant_saisi("1.730,10"), Some(1730.1));
        assert_eq!(montant_saisi("1,730.10"), Some(1730.1));
        assert_eq!(montant_saisi("EUR 450"), Some(450.0));
        assert_eq!(montant_saisi("80,1"), Some(80.1));
        assert_eq!(montant_saisi(""), None);
        assert_eq!(montant_saisi("abc"), None);
        assert_eq!(montant_saisi("0"), None);
        assert_eq!(montant_saisi("-12"), None);
        assert_eq!(montant_saisi("1-2"), None);
    }

    /// Marc : n° 3 (1 200, 01/10), n° 5 (450, 02/11), n° 7 (80,10, 01/12) en attente ;
    /// Léa : n° 4 (99).
    fn trois_en_attente() -> Vec<Envoi> {
        vec![
            facture("Marc", "marc@exemple.fr", "5", "450", "2026-11-02"),
            facture("Marc", "marc@exemple.fr", "3", "1200", "2026-10-01"),
            facture("Léa", "lea@exemple.fr", "4", "99", "2026-10-15"),
            facture("Marc", "marc@exemple.fr", "7", "80.10", "2026-12-01"),
        ]
    }

    #[test]
    fn un_seul_virement_pour_tout_le_solde() {
        let v = trois_en_attente();
        assert_eq!(solde_en_attente(&v, 0), Some(1730.1));
        // Le solde exact règle les trois, de la plus ancienne à la plus récente.
        assert_eq!(
            reglement_recu(&v, 0, 1730.10),
            Reglement::Plusieurs(vec![1, 0, 3])
        );
        // Le montant de la facture elle-même : elle seule.
        assert_eq!(reglement_recu(&v, 0, 450.0), Reglement::Seule);
        // Les deux plus anciennes.
        assert_eq!(
            reglement_recu(&v, 0, 1650.0),
            Reglement::Plusieurs(vec![1, 0])
        );
        // La seule combinaison exacte qui comprend la facture choisie.
        assert_eq!(
            reglement_recu(&v, 3, 530.10),
            Reglement::Plusieurs(vec![0, 3])
        );
        // Un montant qui ne correspond à rien.
        assert_eq!(reglement_recu(&v, 0, 500.0), Reglement::Inconnu);
        // Une combinaison sans la facture choisie ne compte pas.
        assert_eq!(reglement_recu(&v, 3, 1650.0), Reglement::Inconnu);
        // Léa n'a qu'une facture : pas de solde groupé, et les factures de Marc
        // n'entrent jamais dans ses combinaisons.
        assert_eq!(solde_en_attente(&v, 2), None);
        assert_eq!(reglement_recu(&v, 2, 99.0), Reglement::Seule);
        assert_eq!(reglement_recu(&v, 2, 549.0), Reglement::Inconnu);
    }

    #[test]
    fn un_seul_virement_prudent() {
        let mut v = trois_en_attente();
        // Une facture réglée sort du solde.
        v[1].regler(jour("2026-10-31"));
        assert_eq!(solde_en_attente(&v, 0), Some(530.1));
        assert_eq!(
            reglement_recu(&v, 0, 530.10),
            Reglement::Plusieurs(vec![0, 3])
        );
        assert_eq!(reglement_recu(&v, 0, 1730.10), Reglement::Inconnu);
        // Deux combinaisons possibles : on ne devine pas.
        let mut v = trois_en_attente();
        v.push(facture("Marc", "marc@exemple.fr", "8", "450", "2026-12-03"));
        v.push(facture(
            "Marc",
            "marc@exemple.fr",
            "9",
            "80.10",
            "2026-12-04",
        ));
        assert_eq!(reglement_recu(&v, 3, 530.10), Reglement::Inconnu);
        // Sans montant, une facture n'entre dans aucune combinaison.
        let mut v = trois_en_attente();
        v[0].montant.clear();
        assert_eq!(reglement_recu(&v, 0, 1730.10), Reglement::Inconnu);
        assert_eq!(
            reglement_recu(&v, 1, 1280.10),
            Reglement::Plusieurs(vec![1, 3])
        );
        // Un devis, un indice hors liste, un montant nul : rien.
        let mut v = trois_en_attente();
        v[0].genre = Genre::Devis;
        assert_eq!(reglement_recu(&v, 0, 450.0), Reglement::Inconnu);
        assert_eq!(reglement_recu(&v, 99, 450.0), Reglement::Inconnu);
        assert_eq!(reglement_recu(&v, 1, 0.0), Reglement::Inconnu);
        assert_eq!(solde_en_attente(&v, 99), None);
    }

    #[test]
    fn un_seul_virement_beaucoup_de_factures() {
        // Vingt factures de 10 € : le solde se reconnaît, la recherche de
        // combinaisons s'arrête prudemment.
        let v: Vec<Envoi> = (0..20)
            .map(|n| {
                facture(
                    "Marc",
                    "marc@exemple.fr",
                    &n.to_string(),
                    "10",
                    &jour("2026-01-01").plus(n).iso(),
                )
            })
            .collect();
        assert!(matches!(reglement_recu(&v, 5, 200.0), Reglement::Plusieurs(l) if l.len() == 20));
        assert!(
            matches!(reglement_recu(&v, 5, 60.0), Reglement::Plusieurs(l) if l == (0..6).collect::<Vec<_>>())
        );
        assert_eq!(reglement_recu(&v, 5, 30.0), Reglement::Inconnu);
    }

    #[test]
    fn le_virement_qui_ne_tombe_pas_juste() {
        let aujourdhui = jour("2026-12-14");
        let mut v = trois_en_attente();
        // 500 € reçus sur la facture n° 3 (1 200 €) : un vrai règlement partiel.
        let m = manque(&v[1], 500.0).unwrap();
        assert_eq!(m.reste, 700.0);
        assert!(!m.petit);
        v[1].encaisser(500.0, jour("2026-12-10"), aujourdhui, false);
        assert!(!v[1].clos);
        assert_eq!(v[1].reste_du(), Some(700.0));
        assert_eq!(v[1].rappel_le, aujourdhui.plus(crate::relance::DELAI).iso());
        assert_eq!(v[1].paiements[0].le, "2026-12-10");
        // Le solde et les combinaisons ne comptent plus que le reste dû.
        assert_eq!(solde_en_attente(&v, 0), Some(1230.1));
        assert_eq!(reglement_recu(&v, 1, 700.0), Reglement::Seule);
        assert_eq!(
            reglement_recu(&v, 0, 1230.10),
            Reglement::Plusieurs(vec![1, 0, 3])
        );
        // Le relevé : 500 € déjà réglés, reste exact sur la ligne.
        let r = releve(&v, &v[1], aujourdhui).unwrap();
        assert_eq!(r.regle, 500.0);
        assert_eq!(r.du(), 1230.1);
        let texte = r.source("", aujourdhui);
        assert!(
            texte
                .replace('\u{a0}', " ")
                .contains("500,00 € déjà reçus, reste 700,00 €"),
            "{texte}"
        );
        // 699 € reçus ensuite : 1 € d'écart, petit ; on l'accepte.
        let m = manque(&v[1], 699.0).unwrap();
        assert!(m.petit && (m.reste - 1.0).abs() < 1e-9);
        v[1].encaisser(699.0, aujourdhui, aujourdhui, true);
        assert!(v[1].clos);
        assert_eq!(v[1].regle_le, aujourdhui.iso());
        assert_eq!(v[1].ecart_accepte(), Some(1.0));
        // Close, la facture compte pour son montant entier dans le relevé.
        let r = releve(&v, &v[1], aujourdhui).unwrap();
        assert_eq!(r.du(), 530.1);
    }

    #[test]
    fn petit_ecart_ou_trop_percu() {
        let v = trois_en_attente();
        // 3 % de 1 200 € = 36 € : plafonné à 25 €.
        assert!(manque(&v[1], 1180.0).unwrap().petit);
        assert!(!manque(&v[1], 1170.0).unwrap().petit);
        // 80,10 € : 3 % = 2,40 € ; 0,80 € passe toujours.
        assert!(manque(&v[3], 79.30).unwrap().petit);
        assert!(manque(&v[3], 77.70).unwrap().petit);
        assert!(!manque(&v[3], 77.0).unwrap().petit);
        // Le compte juste ou plus : pas de manque.
        assert_eq!(manque(&v[1], 1200.0), None);
        assert_eq!(manque(&v[1], 1500.0), None);
        assert_eq!(trop_percu(&v[1], 1250.0), Some(50.0));
        assert_eq!(trop_percu(&v[1], 1200.0), None);
        // Montant inconnu, devis, montant absurde : rien.
        let mut sans = v[1].clone();
        sans.montant.clear();
        assert_eq!(manque(&sans, 10.0), None);
        let mut devis = v[1].clone();
        devis.genre = Genre::Devis;
        assert_eq!(manque(&devis, 10.0), None);
        assert_eq!(manque(&v[1], f64::NAN), None);
        assert_eq!(manque(&v[1], -5.0), None);
    }
}
