//! Comparer deux documents : paragraphe par paragraphe, puis mot à mot dans les
//! paragraphes modifiés (algorithme de Myers, voir [`crate::diff`]).
//!
//! La comparaison donne :
//!
//! - un **document CriticMarkup** ([`Comparison::critic`]) : la nouvelle version
//!   où chaque différence est une marque de révision (`{++ajout++}`,
//!   `{--retrait--}`, `{~~ancien~>nouveau~~}`), que le panneau « Modifications »
//!   accepte ou refuse une à une. Tout accepter redonne le nouveau texte, tout
//!   refuser l'ancien ;
//! - un **résumé** ([`CompareSummary`]) : paragraphes ajoutés, supprimés,
//!   modifiés, déplacés, mots ajoutés et retirés ;
//! - un **PDF de comparaison** ([`Comparison::redline_pdf`]) : ajouts soulignés
//!   en vert, suppressions barrées en rouge, résumé en tête.
//!
//! ```
//! use varium_core::comparer::compare;
//! let c = compare("# Titre\nBonjour Marc.\nÀ bientôt.", "# Titre\nBonjour Julie.\nÀ bientôt.");
//! assert_eq!(c.critic, "# Titre\nBonjour {~~Marc~>Julie~~}.\nÀ bientôt.");
//! assert_eq!(c.summary.changed, 1);
//! assert_eq!(varium_core::critic::tout_accepter(&c.critic), "# Titre\nBonjour Julie.\nÀ bientôt.");
//! ```

use std::collections::HashMap;

use crate::diff::{Op, diff, jetons};
use crate::lang::Lang;

/// Réglages de la comparaison.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompareOptions {
    /// Auteur des marques (signature `{>>auteur · date<<}`), vide : pas de signature.
    pub author: String,
    /// Date des marques (`2026-12-13`).
    pub date: String,
    /// Langue des remarques écrites dans le texte (paragraphes déplacés).
    pub lang: Lang,
}

/// Ce qui est arrivé à un paragraphe (une ligne de la source).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParaChange {
    Unchanged {
        old: usize,
        new: usize,
    },
    Added {
        new: usize,
    },
    Removed {
        old: usize,
    },
    /// Modifié mot à mot.
    Changed {
        old: usize,
        new: usize,
        words_added: usize,
        words_removed: usize,
    },
    /// Déplacé sans changement (de la ligne `old` à la ligne `new`).
    Moved {
        old: usize,
        new: usize,
    },
}

/// Le résumé d'une comparaison.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompareSummary {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub moved: usize,
    pub unchanged: usize,
    pub words_added: usize,
    pub words_removed: usize,
}

impl CompareSummary {
    /// Aucune différence.
    pub fn is_identical(&self) -> bool {
        self.added + self.removed + self.changed + self.moved == 0
    }

    /// Le résumé en une phrase, dans la langue donnée.
    pub fn text(&self, lang: Lang) -> String {
        if self.is_identical() {
            return tr(lang, &IDENTIQUES, &[]).to_string();
        }
        let args = [
            self.added,
            self.removed,
            self.changed,
            self.moved,
            self.words_added,
            self.words_removed,
        ]
        .map(|n| n.to_string());
        remplir(tr(lang, &RESUME, &[]), &args)
    }
}

/// Le résultat d'une comparaison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// Le nouveau document, différences en marques de révision.
    pub critic: String,
    pub summary: CompareSummary,
    /// Le sort de chaque paragraphe, dans l'ordre du document comparé.
    pub changes: Vec<ParaChange>,
}

// ---------------------------------------------------------------------------------
// Textes (six langues)
// ---------------------------------------------------------------------------------

/// Langues dans l'ordre de [`Lang::ALL`].
pub(crate) fn tr<'a>(lang: Lang, t: &'a [&'a str; 6], _args: &[String]) -> &'a str {
    let i = Lang::ALL.iter().position(|&l| l == lang).unwrap_or(0);
    t[i]
}

/// Remplace `{0}`, `{1}`… par les arguments.
pub(crate) fn remplir(modele: &str, args: &[String]) -> String {
    let mut out = modele.to_string();
    for (k, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{k}}}"), a);
    }
    out
}

const IDENTIQUES: [&str; 6] = [
    "Les deux documents sont identiques.",
    "The two documents are identical.",
    "Los dos documentos son idénticos.",
    "Die beiden Dokumente sind identisch.",
    "I due documenti sono identici.",
    "Os dois documentos são idênticos.",
];
const RESUME: [&str; 6] = [
    "Paragraphes : {0} ajoutés, {1} supprimés, {2} modifiés, {3} déplacés. Mots : {4} ajoutés, {5} retirés.",
    "Paragraphs: {0} added, {1} deleted, {2} changed, {3} moved. Words: {4} added, {5} removed.",
    "Párrafos: {0} añadidos, {1} eliminados, {2} modificados, {3} movidos. Palabras: {4} añadidas, {5} quitadas.",
    "Absätze: {0} hinzugefügt, {1} gelöscht, {2} geändert, {3} verschoben. Wörter: {4} hinzugefügt, {5} entfernt.",
    "Paragrafi: {0} aggiunti, {1} eliminati, {2} modificati, {3} spostati. Parole: {4} aggiunte, {5} rimosse.",
    "Parágrafos: {0} adicionados, {1} eliminados, {2} alterados, {3} movidos. Palavras: {4} adicionadas, {5} removidas.",
];
const DEPLACE_VERS: [&str; 6] = [
    "Paragraphe déplacé (ligne {0} de la nouvelle version)",
    "Paragraph moved (line {0} of the new version)",
    "Párrafo movido (línea {0} de la nueva versión)",
    "Absatz verschoben (Zeile {0} der neuen Fassung)",
    "Paragrafo spostato (riga {0} della nuova versione)",
    "Parágrafo movido (linha {0} da nova versão)",
];
const DEPLACE_DEPUIS: [&str; 6] = [
    "Paragraphe déplacé (ligne {0} de l'ancienne version)",
    "Paragraph moved (line {0} of the old version)",
    "Párrafo movido (línea {0} de la versión anterior)",
    "Absatz verschoben (Zeile {0} der alten Fassung)",
    "Paragrafo spostato (riga {0} della versione precedente)",
    "Parágrafo movido (linha {0} da versão anterior)",
];
const TITRE_COMPARAISON: [&str; 6] = [
    "Comparaison des versions",
    "Comparison of versions",
    "Comparación de versiones",
    "Versionsvergleich",
    "Confronto delle versioni",
    "Comparação de versões",
];

// ---------------------------------------------------------------------------------
// Comparaison
// ---------------------------------------------------------------------------------

/// Nombre de mots d'un texte.
fn mots(s: &str) -> usize {
    jetons(s)
        .iter()
        .filter(|t| t.chars().next().is_some_and(char::is_alphanumeric))
        .count()
}

/// Ressemblance de deux lignes (0 à 1) : part des mots communs.
fn ressemblance(a: &str, b: &str) -> f64 {
    let ma: Vec<&str> = jetons(a)
        .into_iter()
        .filter(|t| t.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    let mb: Vec<&str> = jetons(b)
        .into_iter()
        .filter(|t| t.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    if ma.is_empty() && mb.is_empty() {
        return if a.trim() == b.trim() { 1.0 } else { 0.0 };
    }
    let communs: usize = diff(&ma, &mb)
        .iter()
        .filter(|e| e.op == Op::Egal)
        .map(|e| e.a.len())
        .sum();
    2.0 * communs as f64 / (ma.len() + mb.len()) as f64
}

/// Préfixe de bloc d'une ligne : retrait, `#`, puce, numéro, `>`, alignement.
fn prefixe(l: &str) -> &str {
    let b = l.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    let debut = i;
    let rest = &l[i..];
    let fin = if rest.starts_with('#') {
        let h = rest.bytes().take_while(|c| *c == b'#').count();
        (rest.as_bytes().get(h) == Some(&b' ')).then_some(h + 1)
    } else if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("> ") {
        Some(2)
    } else if rest.starts_with("-> ") {
        Some(3)
    } else {
        let d = rest.bytes().take_while(u8::is_ascii_digit).count();
        (d > 0 && rest[d..].starts_with(". ")).then_some(d + 2)
    };
    match fin {
        Some(f) => &l[..debut + f],
        None => &l[..debut],
    }
}

/// Une marque CriticMarkup (rien pour un texte vide), signée si demandé.
fn marque(out: &mut String, ouv: &str, ferm: &str, texte: &str, sig: &str) {
    if texte.is_empty() {
        return;
    }
    out.push_str(ouv);
    out.push_str(texte);
    out.push_str(ferm);
    out.push_str(sig);
}

/// Ligne modifiée : préfixe commun puis différences mot à mot.
fn ligne_modifiee(out: &mut String, a: &str, b: &str, sig: &str) -> (usize, usize) {
    let (pa, pb) = (prefixe(a), prefixe(b));
    let (corps_a, corps_b) = if pa == pb && !pa.is_empty() {
        out.push_str(pa);
        (&a[pa.len()..], &b[pb.len()..])
    } else {
        (a, b)
    };
    let ta = jetons(corps_a);
    let tb = jetons(corps_b);
    let eds = diff(&ta, &tb);
    let (mut ajoutes, mut retires) = (0, 0);
    let mut k = 0;
    while k < eds.len() {
        let e = &eds[k];
        match e.op {
            Op::Egal => out.push_str(&tb[e.b.clone()].concat()),
            Op::Retrait => {
                let ancien = ta[e.a.clone()].concat();
                retires += mots(&ancien);
                if let Some(s) = eds.get(k + 1).filter(|s| s.op == Op::Ajout) {
                    let nouveau = tb[s.b.clone()].concat();
                    ajoutes += mots(&nouveau);
                    out.push_str("{~~");
                    out.push_str(&ancien);
                    out.push_str("~>");
                    out.push_str(&nouveau);
                    out.push_str("~~}");
                    out.push_str(sig);
                    k += 1;
                } else {
                    marque(out, "{--", "--}", &ancien, sig);
                }
            }
            Op::Ajout => {
                let nouveau = tb[e.b.clone()].concat();
                ajoutes += mots(&nouveau);
                marque(out, "{++", "++}", &nouveau, sig);
            }
        }
        k += 1;
    }
    (ajoutes, retires)
}

/// Compare deux documents (réglages par défaut : marques non signées, français).
pub fn compare(old_src: &str, new_src: &str) -> Comparison {
    compare_with(old_src, new_src, &CompareOptions::default())
}

/// Compare deux documents. Jamais de panique ; pour des sources sans marques de
/// révision, `tout_accepter(critic) == new_src` et `tout_refuser(critic) == old_src`.
pub fn compare_with(old_src: &str, new_src: &str, o: &CompareOptions) -> Comparison {
    let a: Vec<&str> = old_src.split('\n').collect();
    let b: Vec<&str> = new_src.split('\n').collect();
    let sig = crate::critic::signature(&o.author, &o.date).unwrap_or_default();
    // 1. Lignes : égales, puis zones de remplacement.
    let eds = diff(&a, &b);
    // Changements par ligne, dans l'ordre du nouveau texte (les retraits à leur place).
    #[derive(Clone, Copy)]
    enum Etape {
        Egal(usize, usize),
        Retrait(usize),
        Ajout(usize),
        Modif(usize, usize),
    }
    let mut etapes: Vec<Etape> = Vec::new();
    let mut k = 0;
    while k < eds.len() {
        let e = &eds[k];
        match e.op {
            Op::Egal => {
                for (i, j) in e.a.clone().zip(e.b.clone()) {
                    etapes.push(Etape::Egal(i, j));
                }
                k += 1;
            }
            _ => {
                // Zone : retraits et ajouts consécutifs.
                let mut ret: Vec<usize> = Vec::new();
                let mut aj: Vec<usize> = Vec::new();
                while let Some(e) = eds.get(k).filter(|e| e.op != Op::Egal) {
                    match e.op {
                        Op::Retrait => ret.extend(e.a.clone()),
                        _ => aj.extend(e.b.clone()),
                    }
                    k += 1;
                }
                // Appariement dans l'ordre : chaque ajout avec le prochain retrait
                // qui lui ressemble (au moins la moitié des mots).
                let mut paires: Vec<(usize, usize)> = Vec::new();
                let mut depuis = 0;
                if ret.len() * aj.len() <= 250_000 {
                    for &j in &aj {
                        if let Some(p) =
                            (depuis..ret.len()).find(|&p| ressemblance(a[ret[p]], b[j]) >= 0.5)
                        {
                            paires.push((ret[p], j));
                            depuis = p + 1;
                        }
                    }
                }
                let mut ri = 0;
                for &j in &aj {
                    if let Some(&(i, _)) = paires.iter().find(|p| p.1 == j) {
                        while ri < ret.len() && ret[ri] < i {
                            etapes.push(Etape::Retrait(ret[ri]));
                            ri += 1;
                        }
                        ri += 1;
                        etapes.push(Etape::Modif(i, j));
                    } else {
                        etapes.push(Etape::Ajout(j));
                    }
                }
                while ri < ret.len() {
                    etapes.push(Etape::Retrait(ret[ri]));
                    ri += 1;
                }
            }
        }
    }
    // 2. Déplacements : une ligne retirée retrouvée telle quelle ailleurs.
    let significative = |l: &str| l.trim().chars().count() >= 12 || mots(l) >= 3;
    let mut ajouts_par_texte: HashMap<&str, Vec<usize>> = HashMap::new();
    for e in &etapes {
        if let Etape::Ajout(j) = e
            && significative(b[*j])
        {
            ajouts_par_texte.entry(b[*j].trim()).or_default().push(*j);
        }
    }
    let mut deplacee_vers: HashMap<usize, usize> = HashMap::new(); // ancien → nouveau
    let mut deplacee_depuis: HashMap<usize, usize> = HashMap::new(); // nouveau → ancien
    for e in &etapes {
        if let Etape::Retrait(i) = e
            && significative(a[*i])
            && let Some(js) = ajouts_par_texte.get_mut(a[*i].trim())
            && !js.is_empty()
        {
            let j = js.remove(0);
            deplacee_vers.insert(*i, j);
            deplacee_depuis.insert(j, *i);
        }
    }
    // 3. Écriture.
    let mut out = String::with_capacity(new_src.len() + old_src.len() / 4 + 64);
    let mut summary = CompareSummary::default();
    let mut changes = Vec::with_capacity(etapes.len());
    let note = |modele: &[&str; 6], ligne: usize| {
        crate::critic::commentaire(
            &o.author,
            &o.date,
            &remplir(tr(o.lang, modele, &[]), &[(ligne + 1).to_string()]),
        )
    };
    // Chaque ligne garde son saut de ligne, sauf la dernière de sa version : tout
    // accepter redonne exactement le nouveau texte, tout refuser l'ancien.
    let fin_a = |i: usize| i + 1 < a.len();
    let fin_b = |j: usize| j + 1 < b.len();
    let saut = |out: &mut String, ancien: bool, nouveau: bool| match (ancien, nouveau) {
        (true, true) => out.push('\n'),
        (true, false) => marque(out, "{--", "--}", "\n", &sig),
        (false, true) => marque(out, "{++", "++}", "\n", &sig),
        (false, false) => {}
    };
    for e in &etapes {
        match *e {
            Etape::Egal(i, j) => {
                summary.unchanged += 1;
                changes.push(ParaChange::Unchanged { old: i, new: j });
                out.push_str(b[j]);
                saut(&mut out, fin_a(i), fin_b(j));
            }
            Etape::Modif(i, j) => {
                let (wa, wr) = ligne_modifiee(&mut out, a[i], b[j], &sig);
                summary.changed += 1;
                summary.words_added += wa;
                summary.words_removed += wr;
                changes.push(ParaChange::Changed {
                    old: i,
                    new: j,
                    words_added: wa,
                    words_removed: wr,
                });
                saut(&mut out, fin_a(i), fin_b(j));
            }
            Etape::Ajout(j) => {
                let mut t = b[j].to_string();
                if fin_b(j) {
                    t.push('\n');
                }
                match deplacee_depuis.get(&j) {
                    Some(&i) => {
                        summary.moved += 1;
                        changes.push(ParaChange::Moved { old: i, new: j });
                        marque(&mut out, "{++", "++}", &t, "");
                        if !t.is_empty() {
                            out.push_str(&note(&DEPLACE_DEPUIS, i));
                        }
                    }
                    None => {
                        summary.added += 1;
                        summary.words_added += mots(b[j]);
                        changes.push(ParaChange::Added { new: j });
                        marque(&mut out, "{++", "++}", &t, &sig);
                    }
                }
            }
            Etape::Retrait(i) => {
                let mut t = a[i].to_string();
                if fin_a(i) {
                    t.push('\n');
                }
                match deplacee_vers.get(&i) {
                    Some(&j) => {
                        marque(&mut out, "{--", "--}", &t, "");
                        if !t.is_empty() {
                            out.push_str(&note(&DEPLACE_VERS, j));
                        }
                    }
                    None => {
                        summary.removed += 1;
                        summary.words_removed += mots(a[i]);
                        changes.push(ParaChange::Removed { old: i });
                        marque(&mut out, "{--", "--}", &t, &sig);
                    }
                }
            }
        }
    }
    Comparison {
        critic: out,
        summary,
        changes,
    }
}

// ---------------------------------------------------------------------------------
// Version imprimable (PDF de comparaison)
// ---------------------------------------------------------------------------------

/// Vert des ajouts et rouge des suppressions dans la version imprimable.
const VERT: &str = "#1a7f37";
const ROUGE: &str = "#c62828";

/// Entoure chaque ligne non vide de `texte` (préfixe de bloc laissé devant).
fn entourer(texte: &str, couleur: &str, marque_: &str) -> String {
    texte
        .split('\n')
        .map(|l| {
            if l.trim().is_empty() {
                return l.to_string();
            }
            let p = prefixe(l);
            let corps = l[p.len()..].trim();
            if corps.is_empty() {
                return l.to_string();
            }
            format!("{p}{{couleur:{couleur}}}{marque_}{corps}{marque_}{{/}}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Comparison {
    /// La source de la version imprimable : résumé en tête, ajouts soulignés en
    /// vert, suppressions barrées en rouge, remarques en notes.
    pub fn redline_source(&self, lang: Lang) -> String {
        let mut out = format!(
            "## {}\n{}\n\n---\n\n",
            tr(lang, &TITRE_COMPARAISON, &[]),
            self.summary.text(lang)
        );
        let src = &self.critic;
        let mut dernier = 0;
        for m in crate::critic::marques(src) {
            out.push_str(&src[dernier..m.plage.start]);
            use crate::critic::Genre;
            match m.genre {
                Genre::Ajout => out.push_str(&entourer(&m.texte, VERT, "__")),
                Genre::Suppression => out.push_str(&entourer(&m.texte, ROUGE, "~~")),
                Genre::Substitution => {
                    out.push_str(&entourer(&m.texte, ROUGE, "~~"));
                    out.push(' ');
                    out.push_str(&entourer(&m.nouveau, VERT, "__"));
                }
                Genre::Surlignage => out.push_str(&m.texte),
                Genre::Commentaire => {}
            }
            let n = m.note();
            if !n.texte.is_empty() {
                out.push_str(&format!(
                    "\\note{{{}}}",
                    n.texte.replace(['{', '}', '\n'], " ")
                ));
            }
            dernier = m.plage.end;
        }
        out.push_str(&src[dernier..]);
        out
    }

    /// Le PDF de comparaison (même moteur que l'export PDF : polices, en-tête,
    /// pied de page et numéros de la mise en page donnée).
    pub fn redline_pdf(
        &self,
        title: &str,
        values: &crate::render::Values,
        page: &crate::page::PageSetup,
        fonts: &crate::pdf::PdfFonts,
    ) -> Vec<u8> {
        let src = self.redline_source(page.langue);
        let r = crate::critic::avec_vue(crate::critic::Vue::Brute, || {
            crate::export::prepare(&src, values, page)
        });
        crate::pdf::pdf(title, &[r], page, fonts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::critic::{tout_accepter, tout_refuser};

    fn aller_retour(a: &str, b: &str) -> Comparison {
        let c = compare(a, b);
        assert_eq!(
            tout_accepter(&c.critic),
            b,
            "accepter\n{a:?}\n{b:?}\n{}",
            c.critic
        );
        assert_eq!(
            tout_refuser(&c.critic),
            a,
            "refuser\n{a:?}\n{b:?}\n{}",
            c.critic
        );
        c
    }

    #[test]
    fn paragraphes_et_mots() {
        let a = "# Contrat\nLe client paie 100 euros.\nClause de fin.\nSignature";
        let b = "# Contrat de vente\nLe client paie 120 euros par mois.\nUne nouvelle clause.\nClause de fin.\nSignature";
        let c = aller_retour(a, b);
        assert_eq!(c.summary.changed, 2, "{:?}", c.changes);
        assert_eq!(c.summary.added, 1);
        assert_eq!(c.summary.removed, 0);
        assert!(
            c.critic.starts_with("# Contrat{++ de vente++}\n"),
            "{}",
            c.critic
        );
        assert!(
            c.critic.contains("{~~100~>120~~} euros{++ par mois++}."),
            "{}",
            c.critic
        );
        assert!(c.critic.contains("{++Une nouvelle clause.\n++}"));
        assert_eq!(c.summary.words_added, 8);
        assert_eq!(c.summary.words_removed, 1);
        assert_eq!(
            c.summary.text(Lang::En),
            "Paragraphs: 1 added, 0 deleted, 2 changed, 0 moved. Words: 8 added, 1 removed."
        );
    }

    #[test]
    fn deplacements_et_signature() {
        let a = "Premier paragraphe assez long.\nDeuxième paragraphe.\nTroisième paragraphe ici.";
        let b = "Deuxième paragraphe.\nTroisième paragraphe ici.\nPremier paragraphe assez long.";
        let o = CompareOptions {
            author: "Max".into(),
            date: "2026-12-13".into(),
            lang: Lang::Fr,
        };
        let c = compare_with(a, b, &o);
        assert_eq!(tout_accepter(&c.critic), b);
        assert_eq!(tout_refuser(&c.critic), a);
        assert_eq!(c.summary.moved, 1, "{:?}", c.changes);
        assert_eq!(c.summary.added + c.summary.removed, 0);
        assert!(c.critic.contains("Paragraphe déplacé"), "{}", c.critic);
        let marques = crate::critic::marques(&c.critic);
        assert!(
            marques.iter().all(|m| m.note().auteur == "Max"),
            "{marques:?}"
        );
        // Signature des ajouts ordinaires.
        let c = compare_with("a", "a\nb", &o);
        assert!(c.critic.contains("{>>Max · 2026-12-13<<}"), "{}", c.critic);
        assert_eq!(tout_accepter(&c.critic), "a\nb");
    }

    #[test]
    fn cas_limites() {
        for (a, b) in [
            ("", ""),
            ("", "x"),
            ("x", ""),
            ("a\n", "a"),
            ("a", "a\n"),
            ("a\nb\nc", "c\nb\na"),
            ("\n\n", "\n"),
            ("- un\n- deux", "1. un\n- deux"),
            ("# Titre", "## Titre"),
            ("ligne", "ligne\n\nautre"),
            ("x\ny", "y"),
            ("x\ny", "x"),
        ] {
            aller_retour(a, b);
        }
        assert!(compare("pareil\n", "pareil\n").summary.is_identical());
        assert_eq!(
            compare("a", "a").summary.text(Lang::De),
            "Die beiden Dokumente sind identisch."
        );
    }

    #[test]
    fn proprietes_aleatoires() {
        let mut graine = 42u64;
        let mut alea = || {
            graine ^= graine << 13;
            graine ^= graine >> 7;
            graine ^= graine << 17;
            graine
        };
        let mots_ = [
            "le", "chat", "dort", "sur", "la", "table", "# Titre", "- puce", "1. un", "é", "😀",
            "  ", ".", ",", "Marc", "Julie", "x",
        ];
        let texte = |alea: &mut dyn FnMut() -> u64| {
            let lignes = alea() % 8;
            (0..lignes)
                .map(|_| {
                    (0..alea() % 6)
                        .map(|_| mots_[(alea() % mots_.len() as u64) as usize])
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        for _ in 0..400 {
            let a = texte(&mut alea);
            let b = if alea() % 3 == 0 {
                // Petite variation de a.
                let mut l: Vec<String> = a.split('\n').map(String::from).collect();
                if !l.is_empty() {
                    let k = (alea() % l.len() as u64) as usize;
                    l[k].push_str(" ajout");
                    let m = (alea() % l.len() as u64) as usize;
                    let x = l.remove(m);
                    l.push(x);
                }
                l.join("\n")
            } else {
                texte(&mut alea)
            };
            let c = aller_retour(&a, &b);
            let s = c.summary;
            let _ = s.text(Lang::Pt);
            let _ = c.redline_source(Lang::It);
        }
    }

    #[test]
    fn version_imprimable() {
        let c = compare(
            "# Titre\nBonjour Marc.",
            "# Titre\nBonjour Julie.\n- nouvelle puce",
        );
        let s = c.redline_source(Lang::Fr);
        assert!(s.starts_with("## Comparaison des versions\n"), "{s}");
        assert!(
            s.contains("{couleur:#c62828}~~Marc~~{/} {couleur:#1a7f37}__Julie__{/}"),
            "{s}"
        );
        assert!(s.contains("- {couleur:#1a7f37}__nouvelle puce__{/}"), "{s}");
        let pdf = c.redline_pdf(
            "Comparaison",
            &crate::render::Values::default(),
            &crate::page::PageSetup::default(),
            &crate::pdf::PdfFonts::approximate(),
        );
        assert!(pdf.starts_with(b"%PDF"));
    }
}
