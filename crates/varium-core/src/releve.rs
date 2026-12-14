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
        regle: somme(&|l| l.reglee),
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
fn libre(s: &str) -> String {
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
}
