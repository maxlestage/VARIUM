//! Publipostage : un tableau CSV (une ligne par destinataire) → un document par ligne.
//!
//! La première ligne du CSV donne les noms des colonnes. Une colonne remplit la
//! variable de même nom ; la casse, les espaces, les tirets et les accents des
//! en-têtes ne comptent pas (`Prénom`, `prenom` et `PRÉNOM` remplissent `{{prénom}}`).
//! Le séparateur (`;`, `,` ou tabulation) est détecté, comme les exports d'Excel
//! ou de LibreOffice Calc.

use crate::render::{Values, VarType};

/// Un tableau de données.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sheet {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn detect_separator(first_line: &str) -> char {
    let mut best = (',', 0);
    for sep in [';', ',', '\t'] {
        let mut in_quotes = false;
        let n = first_line
            .chars()
            .filter(|c| {
                if *c == '"' {
                    in_quotes = !in_quotes;
                }
                !in_quotes && *c == sep
            })
            .count();
        if n > best.1 {
            best = (sep, n);
        }
    }
    best.0
}

/// Lit un CSV. Les guillemets (`"a; b"`, `""` pour un guillemet) sont gérés.
pub fn parse_csv(text: &str) -> Result<Sheet, String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let sep = detect_separator(first);

    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.trim().is_empty() {
            field.clear();
            in_quotes = true;
        } else if c == sep {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|f| !f.trim().is_empty()) {
                records.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(c);
        }
    }
    if in_quotes {
        return Err("Guillemet non fermé dans le fichier CSV".into());
    }
    row.push(field);
    if row.iter().any(|f| !f.trim().is_empty()) {
        records.push(row);
    }

    let mut it = records.into_iter();
    let headers: Vec<String> = it
        .next()
        .ok_or("Le fichier CSV est vide")?
        .into_iter()
        .map(|h| h.trim().to_string())
        .collect();
    if headers.iter().all(String::is_empty) {
        return Err("La première ligne du CSV doit donner les noms des colonnes".into());
    }
    let width = headers.len();
    let rows = it
        .map(|mut r| {
            r.iter_mut().for_each(|f| *f = f.trim().to_string());
            r.resize(width, String::new());
            r
        })
        .collect();
    Ok(Sheet { headers, rows })
}

/// Forme comparable d'un nom : minuscules, sans accents, `_` pour les séparateurs.
pub fn normalize(name: &str) -> String {
    name.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ÿ' => 'y',
            'ñ' => 'n',
            ' ' | '-' | '.' | '\'' | '’' => '_',
            other => other,
        })
        .collect()
}

/// `15/03/2026` → `2026-03-15` (les tableurs français écrivent les dates ainsi).
fn french_date_to_iso(v: &str) -> Option<String> {
    let mut it = v.trim().split('/');
    let (d, m, y) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() || y.len() != 4 {
        return None;
    }
    let (d, m): (u32, u32) = (d.parse().ok()?, m.parse().ok()?);
    Some(format!("{y}-{m:02}-{d:02}"))
}

impl Sheet {
    /// La colonne qui remplit une variable, si elle existe.
    pub fn column_for(&self, variable: &str) -> Option<usize> {
        let n = normalize(variable);
        self.headers.iter().position(|h| normalize(h) == n)
    }

    /// Les variables du document qu'aucune colonne ne remplit.
    pub fn unmatched<'a>(&self, variables: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        variables
            .into_iter()
            .filter(|v| self.column_for(v).is_none())
            .map(str::to_string)
            .collect()
    }

    /// Les valeurs d'une ligne : celles de `base`, remplacées par les colonnes du CSV.
    pub fn values_for(&self, row: usize, base: &Values, variables: &[String]) -> Values {
        let mut v = base.clone();
        let Some(cells) = self.rows.get(row) else {
            return v;
        };
        for name in variables {
            if let Some(col) = self.column_for(name) {
                let mut cell = cells.get(col).cloned().unwrap_or_default();
                if v.ty(name) == VarType::Date
                    && let Some(iso) = french_date_to_iso(&cell)
                {
                    cell = iso;
                }
                v.set(name.clone(), cell);
            }
        }
        v
    }
}

// ---------------------------------------------------------------------------------
// Publipostage « prêt à envoyer » : un fichier par ligne, dans une archive ZIP
// ---------------------------------------------------------------------------------

/// Format des fichiers produits par [`export_each`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MergeFormat {
    #[default]
    Pdf,
    Docx,
    Odt,
}

impl MergeFormat {
    pub const ALL: [MergeFormat; 3] = [MergeFormat::Pdf, MergeFormat::Docx, MergeFormat::Odt];

    /// Extension des fichiers (sans point).
    pub fn extension(self) -> &'static str {
        match self {
            MergeFormat::Pdf => "pdf",
            MergeFormat::Docx => "docx",
            MergeFormat::Odt => "odt",
        }
    }
}

/// Nombre maximal de lignes produites par [`export_each`].
pub const MAX_MERGE_ROWS: usize = 10_000;

/// Réglages de [`export_each_with`].
#[derive(Debug, Clone, Default)]
pub struct MergeOptions {
    /// Valeurs communes (celles du document), remplacées par les colonnes du CSV.
    pub values: Values,
    /// Mise en page des documents.
    pub page: crate::page::PageSetup,
    /// Dossier dans l'archive (vide : à la racine).
    pub folder: String,
}

/// Un fichier produit, et ce qui lui manque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedFile {
    /// Ligne du CSV (0 pour la première ligne de données).
    pub row: usize,
    /// Nom du fichier dans l'archive (dossier compris).
    pub name: String,
    /// Champs qu'aucune colonne ne remplit (restés `{{…}}` dans le document).
    pub missing: Vec<String>,
    /// Champs dont la colonne est vide sur cette ligne.
    pub empty: Vec<String>,
    /// Taille du fichier en octets.
    pub size: usize,
}

impl MergedFile {
    /// Tous les champs sont remplis.
    pub fn is_complete(&self) -> bool {
        self.missing.is_empty() && self.empty.is_empty()
    }

    /// Le bilan de la ligne dans la langue donnée (vide si rien ne manque).
    pub fn message_in(&self, lang: crate::lang::Lang) -> String {
        use crate::comparer::{remplir, tr};
        let mut parts = Vec::new();
        if !self.missing.is_empty() {
            parts.push(remplir(
                tr(lang, &SANS_COLONNE, &[]),
                &[self.missing.join(", ")],
            ));
        }
        if !self.empty.is_empty() {
            parts.push(remplir(tr(lang, &VIDES, &[]), &[self.empty.join(", ")]));
        }
        if parts.is_empty() {
            return String::new();
        }
        remplir(
            tr(lang, &LIGNE, &[]),
            &[
                (self.row + 1).to_string(),
                self.name.clone(),
                parts.join(" ; "),
            ],
        )
    }
}

const LIGNE: [&str; 6] = [
    "Ligne {0} ({1}) : {2}",
    "Row {0} ({1}): {2}",
    "Fila {0} ({1}): {2}",
    "Zeile {0} ({1}): {2}",
    "Riga {0} ({1}): {2}",
    "Linha {0} ({1}): {2}",
];
const SANS_COLONNE: [&str; 6] = [
    "aucune colonne pour {0}",
    "no column for {0}",
    "ninguna columna para {0}",
    "keine Spalte für {0}",
    "nessuna colonna per {0}",
    "nenhuma coluna para {0}",
];
const VIDES: [&str; 6] = [
    "champs vides : {0}",
    "empty fields: {0}",
    "campos vacíos: {0}",
    "leere Felder: {0}",
    "campi vuoti: {0}",
    "campos vazios: {0}",
];

/// Le résultat d'un publipostage « un fichier par ligne ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeReport {
    /// L'archive ZIP de tous les fichiers.
    pub zip: Vec<u8>,
    pub files: Vec<MergedFile>,
    /// Lignes ignorées au-delà de [`MAX_MERGE_ROWS`].
    pub skipped: usize,
}

impl MergeReport {
    /// Fichiers dont un champ manque ou est vide.
    pub fn incomplete(&self) -> impl Iterator<Item = &MergedFile> {
        self.files.iter().filter(|f| !f.is_complete())
    }
}

/// Un nom de fichier sûr sur tous les systèmes, tiré d'un modèle à champs
/// (`Facture {{numero}} - {{client}}.pdf`) : caractères interdits remplacés,
/// espaces réduits, noms réservés de Windows évités, 120 caractères au plus,
/// extension ajoutée si elle manque. Jamais vide.
pub fn file_name(pattern: &str, values: &Values, extension: &str) -> String {
    let rendu = crate::render::render(pattern, values, crate::render::Missing::Empty);
    let ext = extension.trim_start_matches('.').to_ascii_lowercase();
    let mut s = String::with_capacity(rendu.len());
    for c in rendu.chars() {
        let c = match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        };
        if c.is_whitespace() {
            if !s.ends_with(' ') {
                s.push(' ');
            }
        } else {
            s.push(c);
        }
    }
    let mut base = s.trim().trim_matches('.').trim().to_string();
    // Extension déjà écrite dans le modèle.
    if !ext.is_empty() {
        let suffixe = format!(".{ext}");
        if base.to_ascii_lowercase().ends_with(&suffixe) {
            base.truncate(base.len() - suffixe.len());
            base = base.trim().trim_end_matches('.').trim().to_string();
        }
    }
    let base: String = base.chars().take(120).collect();
    let base = base.trim().trim_end_matches('.').trim();
    let mut base = if base.trim_matches('-').trim().is_empty() {
        "document".to_string()
    } else {
        base.to_string()
    };
    let reserve = base
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let reserves = ["CON", "PRN", "AUX", "NUL"];
    let numerote = (reserve.starts_with("COM") || reserve.starts_with("LPT"))
        && reserve.len() == 4
        && reserve.as_bytes()[3].is_ascii_digit();
    if reserves.contains(&reserve.as_str()) || numerote {
        base.insert(0, '_');
    }
    if ext.is_empty() {
        base
    } else {
        format!("{base}.{ext}")
    }
}

/// Rend `name` unique parmi `pris` (casse ignorée) : « Facture (2).pdf ».
fn unique(name: String, pris: &mut std::collections::HashSet<String>) -> String {
    if pris.insert(name.to_lowercase()) {
        return name;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name.as_str(), ""),
    };
    let mut k = 2;
    loop {
        let n = format!("{stem} ({k}){ext}");
        if pris.insert(n.to_lowercase()) {
            return n;
        }
        k += 1;
    }
}

/// Un document par ligne du tableau, chacun dans son fichier (PDF, DOCX ou ODT)
/// nommé d'après `naming_pattern`, le tout dans une archive ZIP ; avec, pour
/// chaque ligne, les champs qui manquent. Valeurs et mise en page par défaut.
pub fn export_each(
    template: &str,
    rows: &Sheet,
    format: MergeFormat,
    naming_pattern: &str,
) -> MergeReport {
    export_each_with(
        template,
        rows,
        format,
        naming_pattern,
        &MergeOptions::default(),
        &mut |_| true,
    )
}

/// [`export_each`] avec valeurs communes, mise en page et dossier, et un suivi :
/// `progress(fraction)` est appelé après chaque fichier ; s'il renvoie `false`,
/// l'export s'arrête (l'archive contient les fichiers déjà faits).
pub fn export_each_with(
    template: &str,
    rows: &Sheet,
    format: MergeFormat,
    naming_pattern: &str,
    options: &MergeOptions,
    progress: &mut dyn FnMut(f32) -> bool,
) -> MergeReport {
    let variables: Vec<String> = crate::parse::variables(template)
        .into_iter()
        .map(|v| v.name)
        .collect();
    let mut zip = crate::zip::Zip::new();
    let mut files = Vec::new();
    let mut pris = std::collections::HashSet::new();
    let n = rows.rows.len().min(MAX_MERGE_ROWS);
    let page = &options.page;
    let fonts = (format == MergeFormat::Pdf).then(|| crate::mise_en_page::polices_pour(page.font));
    let dossier = {
        let d = file_name(&options.folder, &Values::default(), "");
        if options.folder.trim().is_empty() {
            String::new()
        } else {
            format!("{d}/")
        }
    };
    let pattern = if naming_pattern.trim().is_empty() {
        "document {{numero_de_ligne}}"
    } else {
        naming_pattern
    };
    for row in 0..n {
        let v = rows.values_for(row, &options.values, &variables);
        // Champs de nommage remplis par les colonnes, même absents du document.
        let mut v_nom = v.clone();
        for (k, h) in rows.headers.iter().enumerate() {
            if !h.is_empty() && v_nom.get(h).is_empty() {
                let cell = rows.rows[row].get(k).cloned().unwrap_or_default();
                v_nom.set(h.clone(), cell.clone());
                v_nom.set(normalize(h), cell);
            }
        }
        v_nom.set("numero_de_ligne", (row + 1).to_string());
        let mut missing = Vec::new();
        let mut empty = Vec::new();
        for p in crate::render::render_pieces(template, &v) {
            if let crate::render::Piece::Missing { name, .. } = p {
                let liste = if rows.column_for(&name).is_some() {
                    &mut empty
                } else {
                    &mut missing
                };
                if !liste.contains(&name) {
                    liste.push(name);
                }
            }
        }
        let nom = unique(
            format!(
                "{dossier}{}",
                file_name(pattern, &v_nom, format.extension())
            ),
            &mut pris,
        );
        let stem = nom
            .rsplit('/')
            .next()
            .unwrap_or(&nom)
            .trim_end_matches(&format!(".{}", format.extension()))
            .to_string();
        let r = crate::export::prepare(template, &v, page);
        let data = match format {
            MergeFormat::Pdf => match &fonts {
                Some(f) => crate::pdf::pdf(&stem, std::slice::from_ref(&r), page, f),
                None => Vec::new(),
            },
            MergeFormat::Docx => crate::docx::docx(&stem, std::slice::from_ref(&r), page),
            MergeFormat::Odt => crate::odt::odt(&stem, std::slice::from_ref(&r), page),
        };
        zip.add(&nom, &data);
        files.push(MergedFile {
            row,
            name: nom,
            missing,
            empty,
            size: data.len(),
        });
        if !progress((row + 1) as f32 / n.max(1) as f32) {
            break;
        }
    }
    MergeReport {
        zip: zip.finish(),
        files,
        skipped: rows.rows.len().saturating_sub(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_francais() {
        let s = parse_csv("\u{FEFF}Prénom;Nom;Ville\r\nMarc;\"Du; pont\";Lyon\r\n\r\nLéa;\"Il dit \"\"oui\"\"\";\n")
            .unwrap();
        assert_eq!(s.headers, ["Prénom", "Nom", "Ville"]);
        assert_eq!(s.rows.len(), 2);
        assert_eq!(s.rows[0][1], "Du; pont");
        assert_eq!(s.rows[1][1], "Il dit \"oui\"");
        assert_eq!(s.rows[1][2], "");
    }

    #[test]
    fn csv_virgules_et_correspondance() {
        let s = parse_csv("prenom,date naissance\nAnne,15/03/1990").unwrap();
        assert_eq!(s.column_for("prénom"), Some(0));
        assert_eq!(s.column_for("date_naissance"), Some(1));
        let mut base = Values::default();
        base.types.insert("date_naissance".into(), VarType::Date);
        let vars = vec![
            "prénom".to_string(),
            "date_naissance".to_string(),
            "x".to_string(),
        ];
        let v = s.values_for(0, &base, &vars);
        assert_eq!(v.get("prénom"), "Anne");
        assert_eq!(v.get("date_naissance"), "1990-03-15");
        assert_eq!(s.unmatched(vars.iter().map(String::as_str)), ["x"]);
    }

    #[test]
    fn csv_vide() {
        assert!(parse_csv("").is_err());
        assert!(parse_csv("a;\"b").is_err());
    }

    #[test]
    fn noms_de_fichiers() {
        let mut v = Values::default();
        v.set("numero", "2026/012")
            .set("client", "Café « Le Zinc » : Lyon");
        assert_eq!(
            file_name("Facture {{numero}} - {{client}}.pdf", &v, "pdf"),
            "Facture 2026-012 - Café « Le Zinc » - Lyon.pdf"
        );
        assert_eq!(file_name("{{absent}}", &v, "pdf"), "document.pdf");
        assert_eq!(file_name("  ..  ", &v, ".odt"), "document.odt");
        assert_eq!(file_name("CON", &v, "docx"), "_CON.docx");
        assert_eq!(file_name("com1.txt", &v, ""), "_com1.txt");
        assert_eq!(file_name("a\u{0}b\tc", &v, "pdf"), "a b c.pdf");
        assert_eq!(file_name(&"x".repeat(500), &v, "pdf").chars().count(), 124);
        let mut pris = std::collections::HashSet::new();
        assert_eq!(unique("A.pdf".into(), &mut pris), "A.pdf");
        assert_eq!(unique("a.pdf".into(), &mut pris), "a (2).pdf");
        assert_eq!(unique("A.pdf".into(), &mut pris), "A (3).pdf");
        assert_eq!(unique("sans".into(), &mut pris), "sans");
        assert_eq!(unique("sans".into(), &mut pris), "sans (2)");
    }

    #[test]
    fn un_fichier_par_ligne() {
        let s = parse_csv(
            "numero;client;montant\n12;Dupont;100\n13;Martin;\n12;Dupont;300\n;;\n14;/etc/passwd;5",
        )
        .unwrap();
        let tpl = "Facture {{numero}} pour {{client}} : {{montant}} € — {{remise}}";
        for format in MergeFormat::ALL {
            let mut vus = 0;
            let r = export_each_with(
                tpl,
                &s,
                format,
                "Facture {{numero}} - {{client}}",
                &MergeOptions {
                    folder: "Factures".into(),
                    ..MergeOptions::default()
                },
                &mut |f| {
                    vus += 1;
                    f <= 1.0
                },
            );
            assert_eq!(vus, 4);
            let noms: Vec<&str> = r.files.iter().map(|f| f.name.as_str()).collect();
            let e = format.extension();
            assert_eq!(
                noms,
                [
                    format!("Factures/Facture 12 - Dupont.{e}"),
                    format!("Factures/Facture 13 - Martin.{e}"),
                    format!("Factures/Facture 12 - Dupont (2).{e}"),
                    format!("Factures/Facture 14 - -etc-passwd.{e}"),
                ]
            );
            assert_eq!(r.files[0].missing, ["remise"]);
            assert!(r.files[0].empty.is_empty());
            assert_eq!(r.files[1].empty, ["montant"]);
            assert_eq!(r.incomplete().count(), 4);
            assert_eq!(
                r.files[1].message_in(crate::lang::Lang::En),
                format!(
                    "Row 2 (Factures/Facture 13 - Martin.{e}): no column for remise ; empty fields: montant"
                )
            );
            let z = crate::zip::ZipReader::new(&r.zip).unwrap();
            assert_eq!(z.names().count(), 4);
            let premier = z.get(noms[0]).unwrap();
            match format {
                MergeFormat::Pdf => assert!(premier.starts_with(b"%PDF")),
                _ => assert!(premier.starts_with(b"PK")),
            }
        }
        // Arrêt demandé après le premier fichier.
        let r = export_each_with(
            tpl,
            &s,
            MergeFormat::Odt,
            "",
            &MergeOptions::default(),
            &mut |_| false,
        );
        assert_eq!(r.files.len(), 1);
        assert_eq!(r.files[0].name, "document 1.odt");
        let vide = export_each("x", &Sheet::default(), MergeFormat::Pdf, "{{a}}");
        assert!(vide.files.is_empty());
        assert!(crate::zip::ZipReader::new(&vide.zip).is_ok());
    }
}
