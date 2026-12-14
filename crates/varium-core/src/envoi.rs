//! « Prêt à envoyer » : le contrôle de dernière minute avant d'envoyer un document, et
//! un nom de fichier propre (sans accents, espaces ni caractères gênants pour les
//! messageries).
//!
//! Le contrôle ne bloque jamais : il liste ce qu'un destinataire verrait de travers
//! (champs restés vides, modifications ou commentaires jamais traités, remarques de
//! révision restantes) pour que l'utilisateur décide en connaissance de cause.

use crate::critic::{self, Genre};
use crate::doc::Para;
use crate::export::Rendered;
use crate::{Lang, Values, check, parse};

/// Ce que le contrôle a trouvé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Point {
    /// Un document sans aucun texte.
    DocumentVide,
    /// Un champ `{{nom}}` sans valeur : il resterait tel quel (ou vide) à l'arrivée.
    ChampVide(String),
    /// Ajouts, suppressions ou remplacements proposés mais ni acceptés ni refusés.
    ModificationsEnAttente(usize),
    /// Commentaires de relecture encore présents dans le texte.
    CommentairesEnAttente(usize),
    /// Remarques de révision (espaces, majuscules, mots répétés…).
    Remarques(usize),
}

impl Point {
    /// Vrai pour ce qui rend l'envoi franchement risqué (le reste est un conseil).
    pub fn grave(&self) -> bool {
        matches!(
            self,
            Point::DocumentVide | Point::ChampVide(_) | Point::ModificationsEnAttente(_)
        )
    }
}

/// Contrôle `src` avec les `valeurs` saisies. Liste vide : prêt à envoyer.
pub fn controler(src: &str, valeurs: &Values, langue: Lang) -> Vec<Point> {
    let mut points = Vec::new();
    let final_ = critic::pour_export(src);
    if final_.trim().is_empty() {
        return vec![Point::DocumentVide];
    }
    // Champs sans valeur (ni valeur par défaut) : on regarde chaque occurrence.
    let mut vus: Vec<String> = Vec::new();
    for seg in parse::parse(src) {
        if let parse::Segment::Var(v) = seg
            && v.formula.is_none()
            && !v.name.starts_with(parse::QR)
            && !v.name.starts_with(parse::SIGNATURE)
            && valeurs.resolve(&v).is_none_or(|r| r.trim().is_empty())
            && !vus.contains(&v.name)
        {
            vus.push(v.name.clone());
        }
    }
    points.extend(vus.into_iter().map(Point::ChampVide));
    let marques = critic::marques(src);
    let modifs = marques
        .iter()
        .filter(|m| {
            matches!(
                m.genre,
                Genre::Ajout | Genre::Suppression | Genre::Substitution
            )
        })
        .count();
    if modifs > 0 {
        points.push(Point::ModificationsEnAttente(modifs));
    }
    let comms = marques
        .iter()
        .filter(|m| {
            matches!(m.genre, Genre::Commentaire | Genre::Surlignage) || m.commentaire.is_some()
        })
        .count();
    if comms > 0 {
        points.push(Point::CommentairesEnAttente(comms));
    }
    let remarques = check::check(&final_, langue).len();
    if remarques > 0 {
        points.push(Point::Remarques(remarques));
    }
    points
}

/// Un courriel prêt à partir avec le PDF : destinataire deviné, objet et message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Courriel {
    /// Adresse du destinataire (vide si aucun champ ne la donne).
    pub a: String,
    pub objet: String,
    pub corps: String,
}

/// Prépare le courriel qui accompagne le document `fichier` (nom du PDF joint) :
///
/// - l'objet reprend le titre, sinon le premier titre du texte, sinon le début du
///   premier paragraphe ;
/// - le message salue, résume le document par son premier vrai paragraphe (au moins
///   huit mots : on saute l'adresse, la date et « Madame, Monsieur, »), annonce la
///   pièce jointe et conclut, dans la langue du document ;
/// - le destinataire est la première adresse valide d'un champ « courriel / e-mail »
///   (en évitant ceux de l'expéditeur).
pub fn courriel(
    titre: &str,
    docs: &[Rendered],
    valeurs: &Values,
    langue: Lang,
    fichier: &str,
    signataire: &str,
) -> Courriel {
    let paras: Vec<&Para> = docs
        .first()
        .map(|d| d.paras.iter().collect())
        .unwrap_or_default();
    let texte = |p: &Para| espaces(&p.plain());
    let premier_titre = paras
        .iter()
        .find(|p| matches!(p, Para::Heading { .. }))
        .map(|p| texte(p))
        .filter(|t| !t.is_empty());
    let courants: Vec<String> = paras
        .iter()
        .filter(|p| matches!(p, Para::Text { .. } | Para::Quote { .. }))
        .map(|p| texte(p))
        .filter(|t| !t.is_empty())
        .collect();
    let resume = courants
        .iter()
        .find(|t| t.split_whitespace().count() >= 8)
        .map(|t| couper(t, 300));
    let titre = espaces(titre);
    let objet = if !titre.is_empty() {
        couper(&titre, 120)
    } else if let Some(t) = premier_titre {
        couper(&t, 120)
    } else if let Some(t) = courants.first() {
        couper(t, 70)
    } else {
        fichier
            .rsplit_once('.')
            .map_or(fichier, |(b, _)| b)
            .to_string()
    };
    let (bonjour, joint, salut) = formules(langue);
    let mut corps = format!("{bonjour}\n\n");
    if let Some(r) = resume {
        corps.push_str(&r);
        corps.push_str("\n\n");
    }
    corps.push_str(&joint.replace("{f}", fichier));
    corps.push_str("\n\n");
    corps.push_str(salut);
    corps.push('\n');
    let signataire = signataire.trim();
    if !signataire.is_empty() {
        corps.push_str(signataire);
        corps.push('\n');
    }
    Courriel {
        a: destinataire(valeurs),
        objet,
        corps,
    }
}

/// Salutation, annonce de la pièce jointe (`{f}` : nom du fichier) et formule finale.
fn formules(langue: Lang) -> (&'static str, &'static str, &'static str) {
    match langue {
        Lang::Fr => (
            "Bonjour,",
            "Vous trouverez ci-joint le document « {f} ».",
            "Bien cordialement,",
        ),
        Lang::En => (
            "Hello,",
            "Please find attached the document “{f}”.",
            "Best regards,",
        ),
        Lang::Es => (
            "Hola:",
            "Le adjunto el documento «{f}».",
            "Un cordial saludo,",
        ),
        Lang::De => (
            "Guten Tag,",
            "Im Anhang finden Sie das Dokument „{f}“.",
            "Mit freundlichen Grüßen",
        ),
        Lang::It => (
            "Buongiorno,",
            "In allegato trova il documento «{f}».",
            "Cordiali saluti,",
        ),
        Lang::Pt => (
            "Olá,",
            "Segue em anexo o documento «{f}».",
            "Com os melhores cumprimentos,",
        ),
    }
}

/// La première adresse valide d'un champ dont le nom parle de courriel, en préférant
/// ceux qui ne désignent pas l'expéditeur.
fn destinataire(valeurs: &Values) -> String {
    const COURRIEL: &[&str] = &[
        "mail",
        "courriel",
        "correo",
        "posta",
        "adresse_electronique",
    ];
    const EXPEDITEUR: &[&str] = &[
        "exp",
        "sender",
        "from",
        "moi",
        "mon_",
        "my_",
        "auteur",
        "author",
        "remitente",
        "absender",
        "mittente",
        "remetente",
    ];
    let mut candidats: Vec<(bool, &str, String)> = Vec::new();
    for (nom, val) in &valeurs.values {
        let n = nom.to_lowercase();
        let parle_courriel =
            COURRIEL.iter().any(|m| n.contains(m)) || valeurs.ty(nom) == crate::VarType::Email;
        let v = val.trim();
        if parle_courriel && crate::render::is_email(v) {
            let expediteur = EXPEDITEUR.iter().any(|m| n.contains(m));
            candidats.push((expediteur, nom, v.to_string()));
        }
    }
    // Ordre : destinataires probables d'abord, puis par nom (BTreeMap : déjà trié).
    candidats.sort_by_key(|(exp, _, _)| *exp);
    candidats
        .into_iter()
        .next()
        .map(|c| c.2)
        .unwrap_or_default()
}

/// Espaces (y compris insécables et retours) ramenées à une seule.
fn espaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Coupe `s` à `max` caractères au plus : à la fin d'une phrase si possible, sinon
/// au dernier mot entier, avec « … ».
fn couper(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let debut: String = s.chars().take(max).collect();
    if let Some(i) = debut.rfind(['.', '!', '?'])
        && i >= max / 3
    {
        return debut[..=i].to_string();
    }
    let mot = debut.rfind(' ').filter(|&i| i > 0).unwrap_or(debut.len());
    format!("{}…", debut[..mot].trim_end_matches([',', ';', ':', ' ']))
}

/// Le lien `mailto:` (RFC 6068) qui ouvre la messagerie sur ce courriel.
pub fn mailto(c: &Courriel) -> String {
    let mut url = String::from("mailto:");
    url.push_str(&pourcent(c.a.trim(), true));
    url.push_str("?subject=");
    url.push_str(&pourcent(&c.objet, false));
    url.push_str("&body=");
    url.push_str(&pourcent(
        &c.corps.replace("\r\n", "\n").replace('\n', "\r\n"),
        false,
    ));
    url
}

/// Encodage « pourcent » : seuls les caractères non réservés restent tels quels
/// (et `@` dans l'adresse).
fn pourcent(s: &str, adresse: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) || (adresse && b == b'@') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Un nom de fichier sûr pour un envoi : accents retirés, séparateurs en `-`, longueur
/// raisonnable, jamais vide. `nom_de_fichier("Lettre de relance — Éric", "pdf")` donne
/// `Lettre-de-relance-Eric.pdf`.
pub fn nom_de_fichier(titre: &str, extension: &str) -> String {
    let mut s = String::new();
    for c in titre.trim().chars() {
        let c = sans_accent(c);
        match c {
            "" => {}
            c if c.chars().all(|x| x.is_ascii_alphanumeric() || x == '_') => s.push_str(c),
            _ => {
                if !s.ends_with('-') {
                    s.push('-');
                }
            }
        }
    }
    let s: String = s.trim_matches('-').chars().take(60).collect();
    let s = s.trim_matches('-');
    let base = if s.is_empty() { "document" } else { s };
    let ext = extension.trim_start_matches('.');
    if ext.is_empty() {
        base.to_string()
    } else {
        format!("{base}.{ext}")
    }
}

/// La lettre sans son accent (ligatures développées) ; les autres alphabets sont
/// conservés tels quels s'ils sont ASCII, sinon retirés.
fn sans_accent(c: char) -> &'static str {
    // Table minimale mais couvrant les six langues de l'interface.
    const T: &[(&str, &str)] = &[
        ("àáâãäåāă", "a"),
        ("ÀÁÂÃÄÅĀĂ", "A"),
        ("çćč", "c"),
        ("ÇĆČ", "C"),
        ("èéêëēę", "e"),
        ("ÈÉÊËĒĘ", "E"),
        ("ìíîïī", "i"),
        ("ÌÍÎÏĪ", "I"),
        ("ñń", "n"),
        ("ÑŃ", "N"),
        ("òóôõöōø", "o"),
        ("ÒÓÔÕÖŌØ", "O"),
        ("ùúûüū", "u"),
        ("ÙÚÛÜŪ", "U"),
        ("ýÿ", "y"),
        ("ÝŸ", "Y"),
        ("œ", "oe"),
        ("Œ", "OE"),
        ("æ", "ae"),
        ("Æ", "AE"),
        ("ß", "ss"),
    ];
    for (liste, rempl) in T {
        if liste.contains(c) {
            return rempl;
        }
    }
    // Les caractères ASCII passent par `char::to_string` côté appelant : on les
    // renvoie via une table statique de 128 entrées.
    if c.is_ascii() {
        const ASCII: &str = "\0\u{1}\u{2}\u{3}\u{4}\u{5}\u{6}\u{7}\u{8}\u{9}\u{a}\u{b}\u{c}\u{d}\u{e}\u{f}\u{10}\u{11}\u{12}\u{13}\u{14}\u{15}\u{16}\u{17}\u{18}\u{19}\u{1a}\u{1b}\u{1c}\u{1d}\u{1e}\u{1f} !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u{7f}";
        let i = c as usize;
        return &ASCII[i..=i];
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nom_propre() {
        assert_eq!(
            nom_de_fichier("Lettre de relance — Éric", "pdf"),
            "Lettre-de-relance-Eric.pdf"
        );
        assert_eq!(
            nom_de_fichier("  Cœur d'été : n°3 !  ", ".pdf"),
            "Coeur-d-ete-n3.pdf"
        );
        assert_eq!(nom_de_fichier("???", "pdf"), "document.pdf");
        assert_eq!(nom_de_fichier("日本語", "pdf"), "document.pdf");
        assert_eq!(nom_de_fichier("Straße_2", ""), "Strasse_2");
        let long = "a".repeat(200);
        assert_eq!(nom_de_fichier(&long, "pdf").len(), 64);
    }

    #[test]
    fn document_vide() {
        assert_eq!(
            controler("  \n ", &Values::default(), Lang::Fr),
            vec![Point::DocumentVide]
        );
    }

    #[test]
    fn champs_vides_une_fois() {
        let mut v = Values::default();
        v.set("nom", "Marc");
        let p = controler("Bonjour {{nom}}, {{ville}} et {{ville}}.", &v, Lang::Fr);
        assert_eq!(p, vec![Point::ChampVide("ville".into())]);
        assert!(p[0].grave());
    }

    #[test]
    fn valeur_par_defaut_suffit() {
        let p = controler(
            "Bonjour {{nom|default:\"ami\"}}.",
            &Values::default(),
            Lang::Fr,
        );
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn revision_en_attente() {
        let mut v = Values::default();
        v.set("x", "1");
        let src = "Voici {++un ajout++} et {>>à vérifier<<} {{x}}.";
        let p = controler(src, &v, Lang::Fr);
        assert!(p.contains(&Point::ModificationsEnAttente(1)), "{p:?}");
        assert!(p.contains(&Point::CommentairesEnAttente(1)), "{p:?}");
    }

    #[test]
    fn document_propre() {
        let mut v = Values::default();
        v.set("nom", "Marc");
        assert!(controler("Bonjour {{nom}}.", &v, Lang::Fr).is_empty());
    }

    fn rendu(src: &str, v: &Values) -> Vec<Rendered> {
        vec![crate::export::prepare(src, v, &crate::PageSetup::default())]
    }

    #[test]
    fn courriel_de_lettre() {
        let mut v = Values::default();
        v.set("email_client", "marc@exemple.fr");
        v.set("email_expediteur", "moi@exemple.fr");
        let src = "Jeanne Martin\n12 rue des Lilas\n\nMadame, Monsieur,\n\nJe vous écris pour résilier mon abonnement à compter du mois prochain, comme le prévoit le contrat. Merci de confirmer.\n\nCordialement";
        let c = courriel(
            "Résiliation",
            &rendu(src, &v),
            &v,
            Lang::Fr,
            "Resiliation.pdf",
            "Jeanne",
        );
        assert_eq!(c.a, "marc@exemple.fr");
        assert_eq!(c.objet, "Résiliation");
        assert!(
            c.corps
                .starts_with("Bonjour,\n\nJe vous écris pour résilier"),
            "{}",
            c.corps
        );
        assert!(c.corps.contains("« Resiliation.pdf »"));
        assert!(
            c.corps.ends_with("Bien cordialement,\nJeanne\n"),
            "{}",
            c.corps
        );
        assert!(!c.corps.contains("Lilas"));
    }

    #[test]
    fn courriel_sans_titre_ni_champ() {
        let v = Values::default();
        let c = courriel(
            " ",
            &rendu("# Rapport annuel\n\nCourt.", &v),
            &v,
            Lang::De,
            "Bericht.pdf",
            "",
        );
        assert_eq!(c.a, "");
        assert_eq!(c.objet, "Rapport annuel");
        assert_eq!(
            c.corps,
            "Guten Tag,\n\nIm Anhang finden Sie das Dokument „Bericht.pdf“.\n\nMit freundlichen Grüßen\n"
        );
        // Document vide : l'objet vient du nom du fichier.
        let c = courriel("", &[], &v, Lang::En, "notes.pdf", "");
        assert_eq!(c.objet, "notes");
        assert!(c.corps.starts_with("Hello,"));
    }

    #[test]
    fn adresse_invalide_ignoree() {
        let mut v = Values::default();
        v.set("courriel", "pas une adresse");
        v.set("mail_2", "ana@ejemplo.es");
        let c = courriel("x", &[], &v, Lang::Es, "x.pdf", "");
        assert_eq!(c.a, "ana@ejemplo.es");
    }

    #[test]
    fn resume_coupe() {
        let long = format!("{} fin.", "mot ".repeat(200));
        let r = couper(&long, 300);
        assert!(r.ends_with('…') && r.chars().count() <= 301, "{r}");
        let phrases = format!(
            "{} Deuxième phrase {}",
            "Première phrase assez longue pour compter. ".repeat(3),
            "x ".repeat(200)
        );
        assert!(couper(&phrases, 300).ends_with("compter."));
    }

    #[test]
    fn lien_mailto() {
        let c = Courriel {
            a: "léa@exemple.fr".into(),
            objet: "Devis n°3 & suite".into(),
            corps: "Bonjour,\nCi-joint.".into(),
        };
        assert_eq!(
            mailto(&c),
            "mailto:l%C3%A9a@exemple.fr?subject=Devis%20n%C2%B03%20%26%20suite&body=Bonjour%2C%0D%0ACi-joint."
        );
    }
}
