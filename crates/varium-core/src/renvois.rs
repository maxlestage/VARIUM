//! Numérotation et renvois : figures, tableaux, équations et titres numérotés
//! automatiquement, et références croisées qui suivent la numérotation.
//!
//! | Écriture | Effet |
//! |---|---|
//! | `Plan du site {#fig:plan}` | légende numérotée : « Figure 1 : Plan du site » |
//! | `Tarifs {#tab:prix}` | légende de tableau : « Tableau 1 : Tarifs » |
//! | `$$ E = mc^2 $$ {#eq:energie}` | équation numérotée « (1) » |
//! | `# Introduction {#sec:intro}` | titre repérable (numéroté avec `numerotation=1.1.1`) |
//! | `{@fig:plan}` | renvoi : « figure 1 » (lien cliquable) |
//! | `{@Fig:plan}` | renvoi en début de phrase : « Figure 1 » |
//! | `{@fig:plan\|page}` | « page 3 » (vrai numéro de page dans la vue page, le PDF, l'ODT et le DOCX) |
//! | `{@fig:plan\|num}` | « 1 » seulement |
//! | `{@fig:plan\|titre}` | le texte de la légende ou du titre |
//!
//! Les genres reconnus : `fig` (aussi `figure`), `tab` (`tableau`, `table`),
//! `eq` (`equation`, `équation`), `sec` (`section`, `titre`). La numérotation
//! des titres se règle dans la mise en page ([`crate::PageSetup::numerotation`] :
//! `1`, `1.1` ou `1.1.1`, nombre de niveaux numérotés).
//!
//! Le traitement a lieu dans [`crate::export::prepare`] : tous les exports en
//! profitent. Les étiquettes sont retirées du texte ; chaque renvoi devient un
//! lien `#genre:nom` ([`crate::doc::Run::lien`]) ; un renvoi à une étiquette
//! inconnue reste visible (`{@fig:x}`), comme un champ sans valeur.

use crate::doc::{Para, ParaFormat, Run, Style};
use crate::lang::Lang;

/// Préfixe du nom d'un renvoi au numéro de page : `page:#fig:plan`.
pub const RENVOI_PAGE: &str = "page:";

/// Genre d'une étiquette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Genre {
    Figure,
    Tableau,
    Equation,
    Section,
}

impl Genre {
    fn lire(s: &str) -> Option<Genre> {
        Some(match s.to_lowercase().as_str() {
            "fig" | "figure" => Genre::Figure,
            "tab" | "tableau" | "table" => Genre::Tableau,
            "eq" | "equation" | "équation" | "eqn" => Genre::Equation,
            "sec" | "section" | "titre" | "chap" | "chapitre" => Genre::Section,
            _ => return None,
        })
    }

    /// Le nom du genre dans la langue (minuscules, sauf en allemand).
    pub fn nom(self, lang: Lang) -> &'static str {
        let t: [&str; 6] = match self {
            Genre::Figure => [
                "figure",
                "figure",
                "figura",
                "Abbildung",
                "figura",
                "figura",
            ],
            Genre::Tableau => ["tableau", "table", "tabla", "Tabelle", "tabella", "tabela"],
            Genre::Equation => [
                "équation",
                "equation",
                "ecuación",
                "Gleichung",
                "equazione",
                "equação",
            ],
            Genre::Section => [
                "section",
                "section",
                "sección",
                "Abschnitt",
                "sezione",
                "secção",
            ],
        };
        t[indice(lang)]
    }
}

fn indice(lang: Lang) -> usize {
    Lang::ALL.iter().position(|&l| l == lang).unwrap_or(0)
}

/// Le mot « page » dans la langue.
pub fn mot_page(lang: Lang) -> &'static str {
    ["page", "page", "página", "Seite", "pagina", "página"][indice(lang)]
}

/// Séparateur entre le numéro d'une légende et son texte (« Figure 1 : … »).
fn separateur(lang: Lang) -> &'static str {
    if lang == Lang::Fr { " : " } else { ": " }
}

/// Guillemets de la langue, autour d'un titre cité.
fn guillemets(lang: Lang, t: &str) -> String {
    match lang {
        Lang::Fr => format!("« {t} »"),
        Lang::En => format!("“{t}”"),
        Lang::De => format!("„{t}“"),
        _ => format!("«{t}»"),
    }
}

fn majuscule(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(p) => p.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Une étiquette posée et son numéro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ancre {
    /// Paragraphe qui porte l'étiquette (indice dans les paragraphes rendus).
    pub para: usize,
    /// `fig:plan` (genre normalisé, puis le nom).
    pub nom: String,
    pub genre: Genre,
    /// Numéro (`3`, `1.2`) ; vide pour un titre non numéroté.
    pub numero: String,
    /// Texte de la légende ou du titre (sans le numéro).
    pub titre: String,
}

impl Ancre {
    /// Le texte d'un renvoi ordinaire (« figure 3 », « section 1.2 », « équation (2) »,
    /// ou le titre entre guillemets pour un titre non numéroté).
    pub fn texte(&self, lang: Lang) -> String {
        if self.numero.is_empty() {
            return guillemets(lang, &self.titre);
        }
        let n = if self.genre == Genre::Equation {
            format!("({})", self.numero)
        } else {
            self.numero.clone()
        };
        format!("{} {n}", self.genre.nom(lang))
    }
}

/// Étiquette `{#genre:nom}` ou renvoi `{@genre:nom|forme}` trouvé dans un texte.
struct Marque {
    debut: usize,
    fin: usize,
    genre: Genre,
    /// Genre écrit avec une majuscule (`{@Fig:…}`).
    majuscule: bool,
    nom: String,
    forme: String,
}

/// Les marques `{<signe>…}` d'un texte (octets).
fn marques(t: &str, signe: char) -> Vec<Marque> {
    let mut out = Vec::new();
    let ouverture = format!("{{{signe}");
    let mut i = 0;
    while let Some(k) = t[i..].find(&ouverture) {
        let debut = i + k;
        i = debut + ouverture.len();
        let Some(f) = t[i..].find('}') else {
            break;
        };
        let corps = &t[i..i + f];
        if corps.is_empty() || corps.len() > 120 || corps.contains(['{', '\n']) {
            continue;
        }
        let (cible, forme) = match corps.split_once('|') {
            Some((c, f)) => (c.trim(), f.trim().to_lowercase()),
            None => (corps.trim(), String::new()),
        };
        let Some((g, nom)) = cible.split_once(':') else {
            continue;
        };
        let Some(genre) = Genre::lire(g.trim()) else {
            continue;
        };
        let nom = nom.trim();
        if nom.is_empty() || nom.contains(char::is_whitespace) {
            continue;
        }
        out.push(Marque {
            debut,
            fin: i + f + 1,
            genre,
            majuscule: g.trim().chars().next().is_some_and(char::is_uppercase),
            nom: nom.to_string(),
            forme,
        });
        i += f + 1;
    }
    out
}

fn cle(genre: Genre, nom: &str) -> String {
    let g = match genre {
        Genre::Figure => "fig",
        Genre::Tableau => "tab",
        Genre::Equation => "eq",
        Genre::Section => "sec",
    };
    format!("{g}:{nom}")
}

/// Niveaux numérotés d'un réglage `1`, `1.1`, `1.1.1` (0 : aucun).
pub fn niveaux(numerotation: &str) -> usize {
    let t = numerotation.trim();
    if t.is_empty() || matches!(t.to_lowercase().as_str(), "non" | "no" | "aucune" | "0") {
        return 0;
    }
    t.split(['.', '-'])
        .filter(|p| !p.trim().is_empty())
        .count()
        .clamp(1, 6)
}

/// Retire les étiquettes d'une suite de morceaux ; renvoie celles trouvées.
fn retirer_etiquettes(runs: &mut Vec<Run>) -> Vec<(Genre, String)> {
    let mut trouvees = Vec::new();
    for r in runs.iter_mut() {
        // Les entrées de la table des matières perdent l'étiquette sans la compter.
        let (texte, compter) = match r {
            Run::Text { text, .. } => (text, true),
            Run::Value { name, text, .. } if name.starts_with(crate::doc::SOMMAIRE) => {
                (text, false)
            }
            _ => continue,
        };
        let ms = marques(texte, '#');
        if ms.is_empty() {
            continue;
        }
        let mut nouveau = String::with_capacity(texte.len());
        let mut dernier = 0;
        for m in ms {
            // L'espace qui précède l'étiquette part avec elle (sinon celle qui suit).
            let mut debut = m.debut.max(dernier);
            let mut fin = m.fin;
            if debut > dernier && texte[..debut].ends_with(' ') {
                debut -= 1;
            } else if texte[fin..].starts_with(' ') {
                fin += 1;
            }
            nouveau.push_str(&texte[dernier..debut]);
            dernier = fin;
            if compter {
                trouvees.push((m.genre, m.nom));
            }
        }
        nouveau.push_str(&texte[dernier..]);
        *texte = nouveau;
    }
    // Espaces en bord de paragraphe.
    if let Some(Run::Text { text, .. }) = runs.last_mut() {
        let t = text.trim_end().len();
        text.truncate(t);
    }
    if let Some(Run::Text { text, .. }) = runs.first_mut() {
        let debut = text.len() - text.trim_start().len();
        text.drain(..debut);
    }
    runs.retain(|r| !matches!(r, Run::Text { text, .. } if text.is_empty()));
    trouvees
}

/// Numérote titres, figures, tableaux et équations, retire les étiquettes et
/// remplace les renvois. `paras` et `formats` restent de même longueur ; les
/// paragraphes qui ne contenaient qu'une étiquette d'équation ou de tableau
/// sont retirés (l'étiquette va au paragraphe précédent).
pub fn numeroter(
    paras: &mut Vec<Para>,
    formats: &mut Vec<ParaFormat>,
    notes: &mut [Vec<Run>],
    numerotation: &str,
    lang: Lang,
) -> Vec<Ancre> {
    let a_faire = |runs: &[Run], signe: char| {
        runs.iter().any(|r| match r {
            Run::Text { text, .. } | Run::Value { text, .. } => {
                text.contains(&format!("{{{signe}"))
            }
            _ => false,
        })
    };
    let n_niveaux = niveaux(numerotation);
    let mut etiquettes = false;
    let mut renvois = false;
    for p in paras.iter_mut() {
        p.pour_chaque_runs(&mut |runs| {
            etiquettes |= a_faire(runs, '#');
            renvois |= a_faire(runs, '@');
        });
    }
    for n in notes.iter() {
        renvois |= a_faire(n, '@');
    }
    if !etiquettes && !renvois && n_niveaux == 0 {
        return Vec::new();
    }
    // 1. Étiquettes.
    let mut trouvees: Vec<(usize, Genre, String)> = Vec::new();
    let mut a_retirer = vec![false; paras.len()];
    for i in 0..paras.len() {
        let mut ici = Vec::new();
        match &mut paras[i] {
            Para::Text { runs, .. }
            | Para::Heading { runs, .. }
            | Para::Item { runs, .. }
            | Para::Quote { runs } => ici = retirer_etiquettes(runs),
            Para::Table(t) => {
                for c in t.rows.iter_mut().flatten() {
                    ici.extend(retirer_etiquettes(c));
                }
            }
            _ => {}
        }
        if ici.is_empty() {
            continue;
        }
        // Une étiquette seule sur sa ligne, après une formule, un tableau : elle
        // appartient au paragraphe précédent.
        let seule = matches!(&paras[i], Para::Text { runs, .. } if runs.is_empty());
        let cible = if seule && i > 0 {
            a_retirer[i] = true;
            i - 1
        } else {
            i
        };
        for (g, n) in ici {
            trouvees.push((cible, g, n));
        }
    }
    // 2. Numéros.
    let mut ancres: Vec<Ancre> = Vec::new();
    let mut compteurs_titres = [0usize; 6];
    let mut numeros_titres: Vec<Option<String>> = Vec::new();
    let (mut n_fig, mut n_tab, mut n_eq) = (0usize, 0usize, 0usize);
    for (i, para) in paras.iter_mut().enumerate() {
        let ici: Vec<(Genre, String)> = trouvees
            .iter()
            .filter(|t| t.0 == i)
            .map(|t| (t.1, t.2.clone()))
            .collect();
        // Titre : numéro selon le réglage.
        let mut numero_titre = String::new();
        if let Para::Heading { level, runs } = para {
            let l = (*level as usize).clamp(1, 6);
            if l <= n_niveaux {
                compteurs_titres[l - 1] += 1;
                for c in compteurs_titres.iter_mut().skip(l) {
                    *c = 0;
                }
                numero_titre = compteurs_titres[..l]
                    .iter()
                    .map(|c| c.max(&1).to_string())
                    .collect::<Vec<_>>()
                    .join(".");
                runs.insert(
                    0,
                    Run::Text {
                        text: format!("{numero_titre} "),
                        style: Style::default(),
                    },
                );
            }
            numeros_titres.push((!numero_titre.is_empty()).then(|| numero_titre.clone()));
        }
        for (genre, nom) in ici {
            let k = cle(genre, &nom);
            if ancres.iter().any(|a| a.nom == k) {
                continue;
            }
            let titre_para = para.plain();
            let (numero, titre) = match (genre, &mut *para) {
                (Genre::Section, Para::Heading { .. }) => {
                    let t = titre_para
                        .strip_prefix(&format!("{numero_titre} "))
                        .unwrap_or(&titre_para)
                        .to_string();
                    (numero_titre.clone(), t)
                }
                (Genre::Equation, Para::Math { tex }) => {
                    n_eq += 1;
                    tex.push_str(&format!(" \\qquad ({n_eq})"));
                    (n_eq.to_string(), String::new())
                }
                (Genre::Equation, p) => {
                    n_eq += 1;
                    if let Para::Text { runs, .. }
                    | Para::Item { runs, .. }
                    | Para::Quote { runs } = p
                    {
                        runs.push(Run::Text {
                            text: format!(" ({n_eq})"),
                            style: Style::default(),
                        });
                    }
                    (n_eq.to_string(), titre_para.clone())
                }
                (Genre::Figure | Genre::Tableau, p) => {
                    let n = if genre == Genre::Figure {
                        n_fig += 1;
                        n_fig
                    } else {
                        n_tab += 1;
                        n_tab
                    };
                    let mot = majuscule(genre.nom(lang));
                    if let Para::Text { runs, .. }
                    | Para::Item { runs, .. }
                    | Para::Quote { runs } = p
                    {
                        let sep = if runs.is_empty() {
                            ""
                        } else {
                            separateur(lang)
                        };
                        runs.insert(
                            0,
                            Run::Text {
                                text: format!("{mot} {n}{sep}"),
                                style: Style {
                                    bold: true,
                                    ..Style::default()
                                },
                            },
                        );
                    }
                    (n.to_string(), titre_para.clone())
                }
                (Genre::Section, _) => (String::new(), titre_para.clone()),
            };
            ancres.push(Ancre {
                para: i,
                nom: k,
                genre,
                numero,
                titre: titre.trim().to_string(),
            });
        }
    }
    // Numéros des titres dans la table des matières.
    if n_niveaux > 0 {
        for p in paras.iter_mut() {
            p.pour_chaque_runs(&mut |runs| {
                for r in runs.iter_mut() {
                    if let Some(k) = r.sommaire()
                        && let Some(Some(num)) = numeros_titres.get(k)
                        && let Run::Value { text, .. } = r
                    {
                        *text = format!("{num} {text}");
                    }
                }
            });
        }
    }
    // 3. Renvois.
    let remplacer = |runs: &mut Vec<Run>| {
        if !runs
            .iter()
            .any(|r| matches!(r, Run::Text { text, .. } if text.contains("{@")))
        {
            return;
        }
        let mut out = Vec::with_capacity(runs.len() + 2);
        for r in runs.drain(..) {
            let Run::Text { text, style } = &r else {
                out.push(r);
                continue;
            };
            let ms = marques(text, '@');
            if ms.is_empty() {
                out.push(r);
                continue;
            }
            let mut dernier = 0;
            for m in ms {
                if m.debut > dernier {
                    out.push(Run::Text {
                        text: text[dernier..m.debut].to_string(),
                        style: *style,
                    });
                }
                dernier = m.fin;
                let k = cle(m.genre, &m.nom);
                let Some(a) = ancres.iter().find(|a| a.nom == k) else {
                    out.push(Run::Missing {
                        name: format!("@{k}"),
                        raw: text[m.debut..m.fin].to_string(),
                        style: *style,
                    });
                    continue;
                };
                let mut t = match m.forme.as_str() {
                    "num" | "numero" | "numéro" | "number" if !a.numero.is_empty() => {
                        a.numero.clone()
                    }
                    "titre" | "title" | "texte" if !a.titre.is_empty() => a.titre.clone(),
                    _ => a.texte(lang),
                };
                if m.majuscule {
                    t = majuscule(&t);
                }
                let page = matches!(m.forme.as_str(), "page" | "p");
                out.push(Run::Value {
                    name: format!("{}#{k}", if page { RENVOI_PAGE } else { crate::doc::LIEN }),
                    text: t,
                    style: *style,
                });
            }
            if dernier < text.len() {
                out.push(Run::Text {
                    text: text[dernier..].to_string(),
                    style: *style,
                });
            }
        }
        *runs = out;
    };
    for p in paras.iter_mut() {
        p.pour_chaque_runs(&mut |runs| remplacer(runs));
    }
    for n in notes.iter_mut() {
        remplacer(n);
    }
    // 4. Paragraphes qui ne contenaient qu'une étiquette.
    if a_retirer.iter().any(|x| *x) {
        let mut nouveaux = vec![0usize; paras.len()];
        let mut k = 0;
        for (i, r) in a_retirer.iter().enumerate() {
            nouveaux[i] = k;
            if !r {
                k += 1;
            }
        }
        let mut i = 0;
        paras.retain(|_| {
            i += 1;
            !a_retirer[i - 1]
        });
        if formats.len() == a_retirer.len() {
            let mut i = 0;
            formats.retain(|_| {
                i += 1;
                !a_retirer[i - 1]
            });
        }
        for a in &mut ancres {
            a.para = nouveaux.get(a.para).copied().unwrap_or(0);
        }
    }
    ancres
}

/// Le texte d'un renvoi au numéro de page (« page 7 »).
pub fn texte_page(lang: Lang, page: usize) -> String {
    format!("{} {page}", mot_page(lang))
}

/// Nom de signet sûr pour Word (lettres, chiffres, `_`, 40 caractères au plus).
pub fn signet_docx(nom: &str) -> String {
    let mut s = String::from("Ref_");
    for c in nom.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else {
            s.push('_');
        }
    }
    // Un suffixe tiré du nom complet distingue les noms tronqués.
    if s.len() > 40 {
        let h = nom
            .bytes()
            .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
        s.truncate(31);
        s.push_str(&format!("_{:08x}", h));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Values;

    fn rendu(src: &str, numerotation: &str, lang: Lang) -> crate::export::Rendered {
        let page = crate::page::PageSetup {
            numerotation: numerotation.into(),
            langue: lang,
            typographie: false,
            ..crate::page::PageSetup::default()
        };
        crate::export::prepare(src, &Values::default(), &page)
    }

    #[test]
    fn legendes_et_renvois() {
        let src = "# Introduction {#sec:intro}\nVoir {@fig:plan} et {@Tab:prix}, {@eq:e|num}, {@sec:intro}.\nPlan du site {#fig:plan}\n| a | b |\n|---|---|\n| 1 | 2 |\n\nTarifs {#tab:prix}\n$$ E = mc^2 $$ {#eq:e}\nInconnu : {@fig:absent}. Page : {@fig:plan|page}";
        let r = rendu(src, "", Lang::Fr);
        let textes: Vec<String> = r.paras.iter().map(Para::plain).collect();
        assert_eq!(textes[0], "Introduction");
        assert_eq!(
            textes[1],
            "Voir figure 1 et Tableau 1, 1, « Introduction »."
        );
        assert_eq!(textes[2], "Figure 1 : Plan du site");
        assert!(
            textes.iter().any(|t| t == "Tableau 1 : Tarifs"),
            "{textes:?}"
        );
        let math = r.paras.iter().find_map(|p| match p {
            Para::Math { tex } => Some(tex.clone()),
            _ => None,
        });
        assert!(math.unwrap().ends_with("\\qquad (1)"));
        assert!(!textes.iter().any(|t| t.contains("{#")), "{textes:?}");
        assert_eq!(r.paras.len(), r.formats.len());
        let derniere = r.paras.last().unwrap();
        assert!(
            derniere
                .runs()
                .iter()
                .any(|x| matches!(x, Run::Missing { raw, .. } if raw == "{@fig:absent}"))
        );
        let page = derniere.runs().iter().find_map(|x| match x {
            Run::Value { name, text, .. } if name.starts_with(RENVOI_PAGE) => {
                Some((name.clone(), text.clone()))
            }
            _ => None,
        });
        assert_eq!(page, Some(("page:#fig:plan".into(), "figure 1".into())));
        // Les liens : `#fig:plan`.
        let liens: Vec<&str> = r.paras[1]
            .runs()
            .iter()
            .filter_map(|x| x.lien().map(|l| l.0))
            .collect();
        assert_eq!(liens, ["#fig:plan", "#tab:prix", "#eq:e", "#sec:intro"]);
        let noms: Vec<&str> = r.ancres.iter().map(|a| a.nom.as_str()).collect();
        assert_eq!(noms, ["sec:intro", "fig:plan", "tab:prix", "eq:e"]);
        // L'ancre de l'équation est sur la formule.
        let eq = r.ancres.iter().find(|a| a.nom == "eq:e").unwrap();
        assert!(matches!(r.paras[eq.para], Para::Math { .. }));
    }

    #[test]
    fn titres_numerotes_et_langues() {
        let src = "\\sommaire\n# Un\n## Un-un {#sec:a}\n## Un-deux\n### Profond\n# Deux\nVoir {@sec:a} p. {@sec:a|num}.";
        let r = rendu(src, "1.1", Lang::En);
        let titres: Vec<String> = r
            .paras
            .iter()
            .filter(|p| matches!(p, Para::Heading { .. }))
            .map(Para::plain)
            .collect();
        assert_eq!(
            titres,
            ["1 Un", "1.1 Un-un", "1.2 Un-deux", "Profond", "2 Deux"]
        );
        let tout: Vec<String> = r.paras.iter().map(Para::plain).collect();
        assert!(
            tout.iter().any(|t| t == "Voir section 1.1 p. 1.1."),
            "{tout:?}"
        );
        // La table des matières reprend les numéros.
        assert!(
            tout.iter().any(|t| t.starts_with("1.2 Un-deux")),
            "{tout:?}"
        );
        let r = rendu("Légende {#fig:x}\n{@fig:x}", "", Lang::De);
        assert_eq!(r.paras[0].plain(), "Abbildung 1: Légende");
        assert_eq!(r.paras[1].plain(), "Abbildung 1");
        assert_eq!(niveaux("1.1.1"), 3);
        assert_eq!(niveaux(""), 0);
        assert_eq!(niveaux("non"), 0);
    }

    #[test]
    fn sans_marque_rien_ne_change() {
        let src = "# Titre\nTexte {avec} accolades {#pas une étiquette} et {@}.";
        let r = rendu(src, "", Lang::Fr);
        assert!(r.ancres.is_empty());
        assert_eq!(
            r.paras[1].plain(),
            "Texte {avec} accolades {#pas une étiquette} et {@}."
        );
        assert_eq!(signet_docx("fig:plan"), "Ref_fig_plan");
        assert!(signet_docx(&"x".repeat(100)).len() <= 40);
    }

    #[test]
    fn jamais_de_panique() {
        let morceaux = [
            "{#",
            "{@",
            "fig:",
            "tab:a",
            "}",
            "|page",
            "{#fig:a}",
            "{@fig:a}",
            "{@Fig:a|num}",
            "\n",
            "$$x$$",
            "# ",
            "| a |",
            "é",
            "{#eq:z}",
            "{@sec:",
            "{@eq:z|titre}",
            " ",
        ];
        let mut graine = 5u64;
        for _ in 0..300 {
            let mut s = String::new();
            for _ in 0..20 {
                graine ^= graine << 13;
                graine ^= graine >> 7;
                graine ^= graine << 17;
                s.push_str(morceaux[(graine % morceaux.len() as u64) as usize]);
            }
            let r = rendu(
                &s,
                if graine.is_multiple_of(2) {
                    "1.1.1"
                } else {
                    ""
                },
                Lang::Pt,
            );
            assert_eq!(r.paras.len(), r.formats.len());
            for a in &r.ancres {
                assert!(a.para < r.paras.len().max(1));
            }
        }
    }

    #[test]
    fn tous_les_exports() {
        let src = "# Début {#sec:debut}\nVoir {@fig:plan}, {@fig:plan|page}.\n\\newpage\nPlan {#fig:plan}\nRetour à {@sec:debut|page}.";
        let page = crate::page::PageSetup {
            numerotation: "1".into(),
            ..crate::page::PageSetup::default()
        };
        let r = crate::export::prepare(src, &Values::default(), &page);
        let docs = [r];
        // Vue page et PDF : ancres placées, numéros de page réels, liens internes.
        let f = crate::pdf::PdfFonts::approximate();
        let mise = crate::mise_en_page::mettre_en_page(
            &docs,
            &page,
            &crate::mise_en_page::Options::new(&f),
            &mut crate::mise_en_page::Cache::new(),
        );
        let a = mise.ancre(0, "fig:plan").unwrap();
        assert_eq!((a.page, a.numero), (1, 2));
        assert_eq!(mise.ancre(0, "sec:debut").unwrap().numero, 1);
        let textes: String = mise.pages[0]
            .elements()
            .iter()
            .filter_map(|e| match e {
                crate::mise_en_page::Element::Texte(t) => Some(t.texte.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(textes.contains("page 2"), "{textes}");
        assert!(mise.pages[0].elements().iter().any(|e| matches!(
            e,
            crate::mise_en_page::Element::Lien { cible: crate::mise_en_page::Cible::Ancre(n), .. } if n == "fig:plan"
        )));
        let pdf = crate::pdf::pdf("t", &docs, &page, &f);
        let brut = String::from_utf8_lossy(&pdf);
        assert!(brut.matches("/Dest [").count() >= 3, "liens internes");
        // HTML : ancres et liens.
        let html = crate::export::html("t", &docs, &page);
        assert!(html.contains("<a id=\"fig:plan\"></a>"), "{html}");
        assert!(html.contains("href=\"#fig:plan\""));
        // ODT : signets, lien et champ de numéro de page.
        let odt = crate::odt::odt("t", &docs, &page);
        let contenu = crate::zip::ZipReader::new(&odt)
            .unwrap()
            .text("content.xml")
            .unwrap();
        assert!(
            contenu.contains("<text:bookmark text:name=\"fig:plan\"/>"),
            "{contenu}"
        );
        assert!(contenu.contains("xlink:href=\"#fig:plan\""));
        assert!(
            contenu.contains("text:reference-format=\"page\" text:ref-name=\"fig:plan\">2<"),
            "{contenu}"
        );
        // DOCX : signets, lien interne, champ PAGEREF.
        let docx = crate::docx::docx("t", &docs, &page);
        let doc = crate::zip::ZipReader::new(&docx)
            .unwrap()
            .text("word/document.xml")
            .unwrap();
        assert!(doc.contains("w:name=\"Ref_fig_plan\""), "{doc}");
        assert!(doc.contains("w:anchor=\"Ref_fig_plan\""));
        assert!(doc.contains("PAGEREF Ref_fig_plan \\h"));
        assert!(doc.contains("PAGEREF Ref_sec_debut"));
        // Texte et LaTeX : le texte du renvoi.
        let txt = crate::export::text(&docs);
        assert!(txt.contains("Voir figure 1, figure 1."), "{txt}");
        assert!(txt.contains("1 Début"));
    }
}
