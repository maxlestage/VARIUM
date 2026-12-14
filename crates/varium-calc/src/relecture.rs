//! « Le classeur se relit » : un contrôle de dernière minute avant d'envoyer un classeur.
//!
//! Il cherche ce qu'un destinataire verrait de travers : cellules en erreur (`#REF!`,
//! `#DIV/0!`…), nombres écrits comme du texte (la somme les ignorerait), formules qui
//! ne suivent pas leurs voisines (une recopie oubliée) ou valeur tapée à la main au
//! milieu d'une colonne de formules, lignes en double, totaux qui oublient les
//! dernières valeurs de leur liste, les premières (ligne insérée en tête) ou une
//! ligne au milieu (`=B2+B3+B5`), totaux qui comptent la ligne d'à côté
//! (`=SOMME(B7:D7)` en E8, entre des voisins qui comptent chacun la leur). Le contrôle ne modifie rien et
//! ne bloque jamais : il donne la liste, l'utilisateur décide.
//!
//! « Corriger en un clic » : [`Workbook::corriger`] et [`Workbook::corriger_tout`]
//! appliquent la correction évidente (nombre remis en nombre, formule recopiée,
//! ligne en double supprimée, plage du total prolongée, total ramené sur sa ligne). Une correction n'est faite que si la remarque est
//! encore vraie, et une ligne en double n'est jamais supprimée si des formules s'y
//! réfèrent (elles deviendraient `#REF!`). Les erreurs de calcul restent à la main.

use std::collections::{BTreeSet, HashMap};

use crate::format::{NumberFormat, parse_number};
use crate::import::number_input;
use crate::refs::CellRef;
use crate::rewrite::shift_formula;
use crate::suit::PlaceOubli;
use crate::value::{CalcError, Value};
use crate::workbook::Workbook;

/// Nombre maximal de remarques rendues (au-delà, la liste ne serait plus lisible).
pub const MAX_REMARQUES: usize = 500;

/// « Le classeur se relit tout seul » : au-delà de ce nombre de cellules remplies,
/// la relecture discrète (après chaque modification) se tait pour ne pas ralentir
/// la saisie ; « Relire le classeur… » reste disponible à la demande.
pub const SEUIL_RELECTURE_DISCRETE: usize = 50_000;

/// Une cellule à souligner dans la grille (relecture discrète).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CelluleSignalee {
    pub feuille: usize,
    pub cellule: CellRef,
    /// Vrai pour un point grave (voir [`Remarque::grave`]) : souligné en orange ;
    /// sinon un simple conseil, souligné en gris.
    pub grave: bool,
}

/// Ce que la relecture a trouvé, avec la feuille et la cellule concernées.
#[derive(Debug, Clone, PartialEq)]
pub enum Remarque {
    /// Une cellule dont le calcul donne une erreur.
    Erreur {
        feuille: usize,
        cellule: CellRef,
        erreur: CalcError,
    },
    /// Un nombre écrit comme du texte : les totaux ne le compteraient pas.
    NombreEnTexte { feuille: usize, cellule: CellRef },
    /// Une formule différente de celles qui l'entourent ; `attendue` est celle qu'on
    /// aurait en recopiant la voisine.
    FormuleIncoherente {
        feuille: usize,
        cellule: CellRef,
        attendue: String,
    },
    /// Une valeur tapée à la main entre deux formules identiques.
    ValeurTapee {
        feuille: usize,
        cellule: CellRef,
        attendue: String,
    },
    /// Une ligne identique à une ligne plus haute (`premiere`, à partir de 0).
    LigneEnDouble {
        feuille: usize,
        ligne: u32,
        premiere: u32,
    },
    /// Un total dont la plage s'arrête avant la fin de la liste : les valeurs
    /// `oubliees` (tapées entre la plage et le total) ne sont pas comptées ;
    /// `attendue` est la formule prolongée (voir [`crate::TotalIncomplet`]).
    TotalIncomplet {
        feuille: usize,
        cellule: CellRef,
        oubliees: Vec<CellRef>,
        attendue: String,
        /// Où sont les valeurs oubliées (fin, tête ou milieu de la liste).
        place: PlaceOubli,
    },
    /// Un total qui compte la ligne (ou la colonne) d'à côté au lieu de la sienne,
    /// contrairement à ses voisins : `visee` est celle comptée aujourd'hui, `bonne`
    /// celle des voisins (à partir de 0), `attendue` la formule corrigée (voir
    /// [`crate::TotalDecale`]).
    TotalDecale {
        feuille: usize,
        cellule: CellRef,
        en_ligne: bool,
        visee: u32,
        bonne: u32,
        attendue: String,
    },
}

impl Remarque {
    /// La feuille concernée.
    pub fn feuille(&self) -> usize {
        match self {
            Remarque::Erreur { feuille, .. }
            | Remarque::NombreEnTexte { feuille, .. }
            | Remarque::FormuleIncoherente { feuille, .. }
            | Remarque::ValeurTapee { feuille, .. }
            | Remarque::LigneEnDouble { feuille, .. }
            | Remarque::TotalIncomplet { feuille, .. }
            | Remarque::TotalDecale { feuille, .. } => *feuille,
        }
    }

    /// La cellule où aller regarder (pour une ligne en double : sa première cellule).
    pub fn cellule(&self) -> CellRef {
        match self {
            Remarque::Erreur { cellule, .. }
            | Remarque::NombreEnTexte { cellule, .. }
            | Remarque::FormuleIncoherente { cellule, .. }
            | Remarque::ValeurTapee { cellule, .. }
            | Remarque::TotalIncomplet { cellule, .. }
            | Remarque::TotalDecale { cellule, .. } => *cellule,
            Remarque::LigneEnDouble { ligne, .. } => CellRef::new(*ligne, 0),
        }
    }

    /// Vrai pour ce qui fausse franchement les résultats (le reste est un conseil).
    pub fn grave(&self) -> bool {
        !matches!(self, Remarque::LigneEnDouble { .. })
    }

    /// Vrai si Varium sait corriger cette remarque d'un clic (tout sauf les erreurs de
    /// calcul, dont la cause est à chercher par l'utilisateur).
    pub fn corrigeable(&self) -> bool {
        !matches!(self, Remarque::Erreur { .. })
    }
}

fn est_formule(saisie: &str) -> bool {
    saisie.starts_with('=')
}

impl Workbook {
    /// Applique la correction d'une remarque (voir [`Remarque::corrigeable`]). Rend
    /// faux sans rien toucher si la remarque n'est plus vraie (classeur modifié
    /// depuis la relecture) ou si la correction casserait d'autres formules.
    pub fn corriger(&mut self, r: &Remarque) -> bool {
        match r {
            Remarque::Erreur { .. } => false,
            Remarque::LigneEnDouble {
                feuille,
                ligne,
                premiere,
            } => self.supprimer_lignes_en_double(*feuille, &[(*ligne, *premiere)]) == 1,
            _ => self.corriger_cellule(r),
        }
    }

    /// Corrige d'un coup toutes les remarques corrigeables de la liste ; rend le
    /// nombre de corrections faites. Les cellules sont corrigées d'abord, puis les
    /// lignes en double sont supprimées de bas en haut pour que les numéros de
    /// ligne restent justes.
    pub fn corriger_tout(&mut self, remarques: &[Remarque]) -> usize {
        let mut faites = remarques
            .iter()
            .filter(|r| !matches!(r, Remarque::LigneEnDouble { .. }))
            .filter(|r| self.corriger_cellule(r))
            .count();
        let mut par_feuille: HashMap<usize, Vec<(u32, u32)>> = HashMap::new();
        for r in remarques {
            if let Remarque::LigneEnDouble {
                feuille,
                ligne,
                premiere,
            } = r
            {
                par_feuille
                    .entry(*feuille)
                    .or_default()
                    .push((*ligne, *premiere));
            }
        }
        for (feuille, lignes) in par_feuille {
            faites += self.supprimer_lignes_en_double(feuille, &lignes);
        }
        faites
    }

    /// Corrige une remarque qui porte sur une seule cellule.
    fn corriger_cellule(&mut self, r: &Remarque) -> bool {
        match r {
            Remarque::NombreEnTexte { feuille, cellule } => {
                let (feuille, cellule) = (*feuille, *cellule);
                if feuille >= self.sheets.len() || est_formule(self.input(feuille, cellule)) {
                    return false;
                }
                let Value::Text(t) = self.value(feuille, cellule) else {
                    return false;
                };
                let Some(n) = parse_number(t.trim()) else {
                    return false;
                };
                // Un format « Texte » forcerait encore le texte : il repasse en
                // « Standard », le reste de la mise en forme est gardé.
                let mut format = self.format(feuille, cellule);
                if format.number == NumberFormat::Text {
                    format.number = NumberFormat::General;
                    self.set_format(feuille, cellule, format);
                }
                self.set_input(feuille, cellule, &number_input(n, NumberFormat::General));
                matches!(self.value(feuille, cellule), Value::Number(_))
            }
            Remarque::FormuleIncoherente {
                feuille,
                cellule,
                attendue,
            }
            | Remarque::ValeurTapee {
                feuille,
                cellule,
                attendue,
            } => {
                let saisie = self.input(*feuille, *cellule);
                if *feuille >= self.sheets.len()
                    || saisie.is_empty()
                    || saisie == attendue
                    || !est_formule(attendue)
                {
                    return false;
                }
                self.set_input(*feuille, *cellule, attendue);
                true
            }
            Remarque::TotalIncomplet {
                feuille,
                cellule,
                attendue,
                ..
            } => match self.total_incomplet(*feuille, *cellule) {
                Some(t) if &t.apres == attendue => {
                    self.set_input(*feuille, *cellule, attendue);
                    true
                }
                _ => false,
            },
            Remarque::TotalDecale {
                feuille,
                cellule,
                attendue,
                ..
            } => {
                let encore_vraie = self
                    .totaux_decales(*feuille)
                    .iter()
                    .any(|t| t.cellule == *cellule && &t.attendue == attendue);
                if encore_vraie {
                    self.set_input(*feuille, *cellule, attendue);
                }
                encore_vraie
            }
            _ => false,
        }
    }

    /// Contenu d'une ligne (colonne, saisie), trié, pour comparer deux lignes.
    fn contenu_ligne(&self, feuille: usize, ligne: u32) -> Vec<(u32, String)> {
        let Some(f) = self.sheets.get(feuille) else {
            return Vec::new();
        };
        let mut contenu: Vec<(u32, String)> = f
            .cells()
            .filter(|(at, c)| at.row == ligne && !c.input.is_empty())
            .map(|(at, c)| (at.col, c.input.clone()))
            .collect();
        contenu.sort_unstable();
        contenu
    }

    /// Nombre de cellules en erreur dans tout le classeur.
    fn nb_erreurs(&self) -> usize {
        (0..self.sheets.len())
            .map(|feuille| {
                self.sheets[feuille]
                    .cells()
                    .filter(|(at, c)| {
                        !c.input.is_empty() && matches!(self.value(feuille, *at), Value::Error(_))
                    })
                    .count()
            })
            .sum()
    }

    /// Supprime les lignes `(ligne, premiere)` encore identiques à leur première
    /// occurrence, de bas en haut. Une suppression qui ferait apparaître des erreurs
    /// (formules qui pointaient vers la ligne) est annulée. Rend le nombre de lignes
    /// supprimées.
    fn supprimer_lignes_en_double(&mut self, feuille: usize, lignes: &[(u32, u32)]) -> usize {
        if feuille >= self.sheets.len() {
            return 0;
        }
        let mut lignes: Vec<(u32, u32)> = lignes
            .iter()
            .copied()
            .filter(|&(ligne, premiere)| {
                premiere < ligne && {
                    let contenu = self.contenu_ligne(feuille, ligne);
                    contenu.len() >= 2 && contenu == self.contenu_ligne(feuille, premiere)
                }
            })
            .collect();
        lignes.sort_unstable_by_key(|l| std::cmp::Reverse(l.0));
        lignes.dedup_by_key(|l| l.0);
        if lignes.is_empty() {
            return 0;
        }
        let erreurs_avant = self.nb_erreurs();
        // D'abord tout d'un coup (le cas courant : personne ne pointe vers ces
        // lignes) ; sinon ligne par ligne, en gardant celles qui ne cassent rien.
        let mut essai = self.clone();
        for &(ligne, _) in &lignes {
            essai.delete_rows(feuille, ligne, 1);
        }
        if essai.nb_erreurs() <= erreurs_avant {
            *self = essai;
            return lignes.len();
        }
        let mut faites = 0;
        for &(ligne, _) in &lignes {
            let mut essai = self.clone();
            essai.delete_rows(feuille, ligne, 1);
            if essai.nb_erreurs() <= erreurs_avant {
                *self = essai;
                faites += 1;
            }
        }
        faites
    }

    /// Relit tout le classeur. Liste vide : rien à signaler. Les remarques sont
    /// classées par feuille, puis par position ; il y en a au plus [`MAX_REMARQUES`].
    pub fn relire(&self) -> Vec<Remarque> {
        let mut sortie = Vec::new();
        for feuille in 0..self.sheets.len() {
            self.relire_feuille(feuille, &mut sortie);
            if sortie.len() >= MAX_REMARQUES {
                break;
            }
        }
        sortie.truncate(MAX_REMARQUES);
        sortie
    }

    /// Relecture discrète, faite en arrière-plan après une modification : la même
    /// que [`Workbook::relire`], sauf sur un très grand classeur (plus de
    /// [`SEUIL_RELECTURE_DISCRETE`] cellules remplies) où elle rend `None` pour ne
    /// pas freiner la saisie.
    pub fn relecture_discrete(&self) -> Option<Vec<Remarque>> {
        let remplies: usize = self
            .sheets
            .iter()
            .map(|f| f.cells().filter(|(_, c)| !c.input.is_empty()).count())
            .sum();
        (remplies <= SEUIL_RELECTURE_DISCRETE).then(|| self.relire())
    }

    /// Les cellules à souligner pour ces remarques : la cellule concernée, ou toutes
    /// les cellules remplies d'une ligne en double. Une cellule signalée à la fois
    /// comme grave et comme conseil n'apparaît qu'une fois, comme grave. Triées par
    /// feuille puis position.
    pub fn cellules_signalees(&self, remarques: &[Remarque]) -> Vec<CelluleSignalee> {
        let mut vues: HashMap<(usize, CellRef), bool> = HashMap::new();
        let mut noter = |feuille: usize, cellule: CellRef, grave: bool| {
            let g = vues.entry((feuille, cellule)).or_insert(grave);
            *g |= grave;
        };
        for r in remarques {
            match r {
                Remarque::LigneEnDouble { feuille, ligne, .. } => {
                    let Some(f) = self.sheets.get(*feuille) else {
                        continue;
                    };
                    for (at, cell) in f.cells() {
                        if at.row == *ligne && !cell.input.is_empty() {
                            noter(*feuille, at, false);
                        }
                    }
                }
                Remarque::TotalIncomplet {
                    feuille,
                    cellule,
                    oubliees,
                    ..
                } => {
                    noter(*feuille, *cellule, true);
                    for c in oubliees {
                        noter(*feuille, *c, true);
                    }
                }
                _ => noter(r.feuille(), r.cellule(), r.grave()),
            }
        }
        let mut sortie: Vec<CelluleSignalee> = vues
            .into_iter()
            .map(|((feuille, cellule), grave)| CelluleSignalee {
                feuille,
                cellule,
                grave,
            })
            .collect();
        sortie.sort_unstable_by_key(|c| (c.feuille, c.cellule));
        sortie
    }

    fn relire_feuille(&self, feuille: usize, sortie: &mut Vec<Remarque>) {
        let f = &self.sheets[feuille];
        let mut vues: BTreeSet<CellRef> = BTreeSet::new();
        let mut trouvees: Vec<Remarque> = Vec::new();

        // 1. Erreurs de calcul.
        for (at, cell) in f.cells() {
            if cell.input.is_empty() {
                continue;
            }
            if let Value::Error(erreur) = self.value(feuille, at) {
                vues.insert(at);
                trouvees.push(Remarque::Erreur {
                    feuille,
                    cellule: at,
                    erreur,
                });
            }
        }

        // 2. Nombres écrits comme du texte (hors codes à zéro initial : codes postaux,
        // téléphones, identifiants).
        for (at, cell) in f.cells() {
            let saisie = cell.input.as_str();
            if saisie.is_empty() || est_formule(saisie) || vues.contains(&at) {
                continue;
            }
            if let Value::Text(t) = self.value(feuille, at) {
                let t = t.trim();
                let code =
                    t.len() > 1 && t.starts_with('0') && t.chars().all(|c| c.is_ascii_digit());
                if !code && parse_number(t).is_some() {
                    vues.insert(at);
                    trouvees.push(Remarque::NombreEnTexte {
                        feuille,
                        cellule: at,
                    });
                }
            }
        }

        // 3. Totaux qui comptent la ligne (ou la colonne) d'à côté : remarque plus
        // précise que « formule incohérente », qui ne la répète donc pas.
        let decales = self.totaux_decales(feuille);
        let deja_decales: BTreeSet<CellRef> = decales.iter().map(|t| t.cellule).collect();
        for t in decales {
            if vues.insert(t.cellule) {
                trouvees.push(Remarque::TotalDecale {
                    feuille,
                    cellule: t.cellule,
                    en_ligne: t.en_ligne,
                    visee: t.visee,
                    bonne: t.bonne,
                    attendue: t.attendue,
                });
            }
        }

        // 4. Formules qui ne suivent pas leurs voisines, en colonne puis en ligne :
        // si les deux voisines, ramenées à cette cellule, donnent la même formule et
        // que la cellule est autre chose, c'est presque toujours une recopie oubliée.
        for sens in [(1, 0), (0, 1)] {
            let (dl, dc) = sens;
            for (at, _) in f.cells() {
                let (Some(avant), Some(apres)) = (
                    at.offset(-i64::from(dl), -i64::from(dc)),
                    at.offset(i64::from(dl), i64::from(dc)),
                ) else {
                    continue;
                };
                let (a, b) = (self.input(feuille, avant), self.input(feuille, apres));
                if !est_formule(a) || !est_formule(b) {
                    continue;
                }
                let (depuis_avant, depuis_apres) =
                    (shift_formula(a, dl, dc), shift_formula(b, -dl, -dc));
                if depuis_avant != depuis_apres || depuis_avant.contains("#REF!") {
                    continue;
                }
                let saisie = self.input(feuille, at);
                if saisie.is_empty() || saisie == depuis_avant || deja_decales.contains(&at) {
                    continue;
                }
                vues.insert(at);
                trouvees.push(if est_formule(saisie) {
                    Remarque::FormuleIncoherente {
                        feuille,
                        cellule: at,
                        attendue: depuis_avant,
                    }
                } else {
                    Remarque::ValeurTapee {
                        feuille,
                        cellule: at,
                        attendue: depuis_avant,
                    }
                });
            }
        }

        // 5. Lignes en double (au moins deux cellules remplies, formules comprises).
        let mut par_ligne: HashMap<u32, Vec<(u32, &str)>> = HashMap::new();
        for (at, cell) in f.cells() {
            if !cell.input.is_empty() {
                par_ligne
                    .entry(at.row)
                    .or_default()
                    .push((at.col, cell.input.as_str()));
            }
        }
        let mut lignes_triees: Vec<u32> = par_ligne.keys().copied().collect();
        lignes_triees.sort_unstable();
        let mut connues: HashMap<Vec<(u32, &str)>, u32> = HashMap::new();
        for ligne in lignes_triees {
            let mut contenu = par_ligne.remove(&ligne).unwrap_or_default();
            if contenu.len() < 2 {
                continue;
            }
            contenu.sort_unstable();
            match connues.get(&contenu) {
                Some(&premiere) => trouvees.push(Remarque::LigneEnDouble {
                    feuille,
                    ligne,
                    premiere,
                }),
                None => {
                    connues.insert(contenu, ligne);
                }
            }
        }

        // 6. Totaux dont la plage s'arrête avant la fin de la liste.
        for t in self.totaux_incomplets(feuille) {
            if vues.insert(t.cellule) {
                trouvees.push(Remarque::TotalIncomplet {
                    feuille,
                    cellule: t.cellule,
                    oubliees: t.oubliees,
                    attendue: t.apres,
                    place: t.place,
                });
            }
        }

        trouvees.sort_by_key(|r| (r.cellule(), !r.grave()));
        sortie.extend(trouvees);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classeur(lignes: &[&[&str]]) -> Workbook {
        let mut wb = Workbook::new();
        for (r, ligne) in lignes.iter().enumerate() {
            for (c, saisie) in ligne.iter().enumerate() {
                wb.set_input(0, CellRef::new(r as u32, c as u32), saisie);
            }
        }
        wb
    }

    #[test]
    fn classeur_propre_rien_a_signaler() {
        let wb = classeur(&[
            &["Produit", "Prix", "Taxe"],
            &["Stylo", "2", "=B2*0,2"],
            &["Cahier", "3", "=B3*0,2"],
            &["Règle", "1", "=B4*0,2"],
        ]);
        assert_eq!(wb.relire(), vec![]);
    }

    #[test]
    fn classeur_vide() {
        assert!(Workbook::new().relire().is_empty());
    }

    #[test]
    fn erreurs_reperees() {
        let wb = classeur(&[&["10", "0", "=A1/B1"]]);
        let r = wb.relire();
        assert_eq!(
            r,
            vec![Remarque::Erreur {
                feuille: 0,
                cellule: CellRef::new(0, 2),
                erreur: CalcError::Div0
            }]
        );
        assert!(r[0].grave());
    }

    #[test]
    fn nombre_en_texte_mais_pas_les_codes() {
        let wb = classeur(&[&["'12", "'07600", "'bonjour", "'1 234,5"]]);
        let r = wb.relire();
        let cellules: Vec<CellRef> = r.iter().map(Remarque::cellule).collect();
        assert_eq!(cellules, vec![CellRef::new(0, 0), CellRef::new(0, 3)]);
    }

    #[test]
    fn valeur_tapee_au_milieu_de_formules() {
        let wb = classeur(&[&["1", "=A1*2"], &["2", "40"], &["3", "=A3*2"]]);
        assert_eq!(
            wb.relire(),
            vec![Remarque::ValeurTapee {
                feuille: 0,
                cellule: CellRef::new(1, 1),
                attendue: "=A2*2".into()
            }]
        );
    }

    #[test]
    fn formule_incoherente_en_colonne() {
        let wb = classeur(&[&["1", "=A1*2"], &["2", "=A2*3"], &["3", "=A3*2"]]);
        assert_eq!(
            wb.relire(),
            vec![Remarque::FormuleIncoherente {
                feuille: 0,
                cellule: CellRef::new(1, 1),
                attendue: "=A2*2".into()
            }]
        );
    }

    #[test]
    fn formule_incoherente_en_ligne() {
        let wb = classeur(&[&["1", "2", "3"], &["=A1*2", "=B1+9", "=C1*2"]]);
        let r = wb.relire();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].cellule(), CellRef::new(1, 1));
    }

    #[test]
    fn un_total_en_bas_n_est_pas_une_incoherence() {
        let wb = classeur(&[&["1", "=A1*2"], &["2", "=A2*2"], &["3", "=SOMME(B1:B2)"]]);
        assert!(wb.relire().is_empty());
    }

    #[test]
    fn lignes_en_double() {
        let wb = classeur(&[
            &["Dupont", "12"],
            &["Martin", "7"],
            &["Dupont", "12"],
            &["Dupont", "13"],
        ]);
        assert_eq!(
            wb.relire(),
            vec![Remarque::LigneEnDouble {
                feuille: 0,
                ligne: 2,
                premiere: 0
            }]
        );
    }

    #[test]
    fn plusieurs_feuilles_et_limite() {
        let mut wb = Workbook::new();
        wb.add_sheet();
        wb.set_input(1, CellRef::new(0, 0), "=1/0");
        let r = wb.relire();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].feuille(), 1);
        // Beaucoup d'erreurs : la liste est bornée.
        let mut grand = Workbook::new();
        for i in 0..(MAX_REMARQUES as u32 + 50) {
            grand.set_input(0, CellRef::new(i, 0), "=1/0");
        }
        assert_eq!(grand.relire().len(), MAX_REMARQUES);
    }

    #[test]
    fn corriger_un_nombre_en_texte() {
        let mut wb = classeur(&[&["'12", "'1 234,5", "=SOMME(A1:B1)"]]);
        assert_eq!(wb.value(0, CellRef::new(0, 2)), Value::Number(0.0));
        let r = wb.relire();
        assert_eq!(r.len(), 2);
        assert!(r.iter().all(Remarque::corrigeable));
        assert!(wb.corriger(&r[0]));
        assert_eq!(wb.value(0, CellRef::new(0, 0)), Value::Number(12.0));
        assert_eq!(wb.corriger_tout(&wb.relire()), 1);
        assert_eq!(wb.value(0, CellRef::new(0, 2)), Value::Number(1246.5));
        assert!(wb.relire().is_empty());
        // Déjà corrigé : la remarque n'est plus vraie, rien ne bouge.
        assert!(!wb.corriger(&r[0]));
    }

    #[test]
    fn corriger_un_nombre_au_format_texte() {
        let mut wb = classeur(&[&["42"]]);
        let a1 = CellRef::new(0, 0);
        let mut f = wb.format(0, a1);
        f.number = NumberFormat::Text;
        f.bold = true;
        wb.set_format(0, a1, f);
        assert_eq!(wb.value(0, a1), Value::Text("42".into()));
        assert_eq!(wb.corriger_tout(&wb.relire()), 1);
        assert_eq!(wb.value(0, a1), Value::Number(42.0));
        assert_eq!(wb.format(0, a1).number, NumberFormat::General);
        assert!(
            wb.format(0, a1).bold,
            "le reste de la mise en forme est gardé"
        );
    }

    #[test]
    fn corriger_formule_et_valeur_tapee() {
        let mut wb = classeur(&[
            &["1", "=A1*2", "=A1*3"],
            &["2", "=A2*5", "40"],
            &["3", "=A3*2", "=A3*3"],
        ]);
        let r = wb.relire();
        assert_eq!(r.len(), 2);
        assert_eq!(wb.corriger_tout(&r), 2);
        assert_eq!(wb.input(0, CellRef::new(1, 1)), "=A2*2");
        assert_eq!(wb.input(0, CellRef::new(1, 2)), "=A2*3");
        assert_eq!(wb.value(0, CellRef::new(1, 2)), Value::Number(6.0));
        assert!(wb.relire().is_empty());
    }

    #[test]
    fn les_erreurs_ne_se_corrigent_pas_seules() {
        let mut wb = classeur(&[&["10", "0", "=A1/B1"]]);
        let r = wb.relire();
        assert!(!r[0].corrigeable());
        assert!(!wb.corriger(&r[0]));
        assert_eq!(wb.corriger_tout(&r), 0);
        assert_eq!(wb.input(0, CellRef::new(0, 2)), "=A1/B1");
    }

    #[test]
    fn supprimer_les_lignes_en_double_de_bas_en_haut() {
        let mut wb = classeur(&[
            &["Dupont", "12"],
            &["Dupont", "12"],
            &["Martin", "7"],
            &["Dupont", "12"],
            &["Martin", "7"],
            &["Durand", "3"],
        ]);
        let r = wb.relire();
        assert_eq!(r.len(), 3);
        assert_eq!(wb.corriger_tout(&r), 3);
        let noms: Vec<String> = (0..4)
            .map(|l| wb.input(0, CellRef::new(l, 0)).to_string())
            .collect();
        assert_eq!(noms, ["Dupont", "Martin", "Durand", ""]);
        assert!(wb.relire().is_empty());
    }

    #[test]
    fn une_ligne_en_double_referencee_est_gardee() {
        let mut wb = classeur(&[&["Dupont", "12"], &["Dupont", "12"], &["Martin", "7"]]);
        wb.add_sheet();
        let nom_feuille = crate::refs::quote_sheet_name(&wb.sheets[0].name);
        wb.set_input(1, CellRef::new(0, 0), &format!("={nom_feuille}!B2"));
        assert_eq!(wb.value(1, CellRef::new(0, 0)), Value::Number(12.0));
        let r: Vec<Remarque> = wb
            .relire()
            .into_iter()
            .filter(|r| matches!(r, Remarque::LigneEnDouble { .. }))
            .collect();
        assert_eq!(r.len(), 1);
        assert!(!wb.corriger(&r[0]));
        assert_eq!(wb.input(0, CellRef::new(1, 0)), "Dupont");
        assert_eq!(wb.value(1, CellRef::new(0, 0)), Value::Number(12.0));
    }

    #[test]
    fn une_ligne_modifiee_depuis_la_relecture_est_gardee() {
        let mut wb = classeur(&[&["Dupont", "12"], &["Dupont", "12"]]);
        let r = wb.relire();
        wb.set_input(0, CellRef::new(1, 1), "13");
        assert!(!wb.corriger(&r[0]));
        assert_eq!(wb.input(0, CellRef::new(1, 1)), "13");
        // Remarques sur une feuille disparue : ignorées sans paniquer.
        let fantome = Remarque::NombreEnTexte {
            feuille: 9,
            cellule: CellRef::new(0, 0),
        };
        assert!(!wb.corriger(&fantome));
        let fantome = Remarque::LigneEnDouble {
            feuille: 9,
            ligne: 1,
            premiere: 0,
        };
        assert_eq!(wb.corriger_tout(&[fantome]), 0);
    }

    #[test]
    fn la_generation_change_a_chaque_modification() {
        let mut wb = classeur(&[&["1", "=A1*2"]]);
        let g1 = wb.generation();
        assert_eq!(wb.generation(), g1, "sans modification, même génération");
        wb.set_input(0, CellRef::new(0, 0), "5");
        let g2 = wb.generation();
        assert_ne!(g1, g2);
        // Un classeur cloné (annulation) garde la génération de son calcul.
        let copie = wb.clone();
        assert_eq!(copie.generation(), g2);
    }

    #[test]
    fn cellules_signalees_par_la_relecture_discrete() {
        let wb = classeur(&[
            &["Produit", "Prix", "Taxe"],
            &["Stylo", "2", "=B2*0,2"],
            &["Cahier", "'3", "=B3*0,2"],
            &["Règle", "1", "=B4*0,2"],
            &["Règle", "1", "=B5*0,2"],
            &["Gomme", "1", "=1/0"],
        ]);
        let remarques = wb.relecture_discrete().expect("petit classeur : relu");
        let cellules = wb.cellules_signalees(&remarques);
        let at = |nom: &str| CellRef::parse(nom).unwrap();
        let grave = |nom: &str| {
            cellules
                .iter()
                .find(|c| c.feuille == 0 && c.cellule == at(nom))
                .map(|c| c.grave)
        };
        assert_eq!(grave("B3"), Some(true), "nombre écrit comme du texte");
        assert_eq!(grave("C6"), Some(true), "division par zéro");
        assert_eq!(
            grave("A1"),
            None,
            "les cellules saines ne sont pas soulignées"
        );
        // Pas de doublon dans la liste, et elle est triée.
        let mut triees = cellules.clone();
        triees.sort_unstable_by_key(|c| (c.feuille, c.cellule));
        triees.dedup_by_key(|c| (c.feuille, c.cellule));
        assert_eq!(triees, cellules);
    }

    #[test]
    fn ligne_en_double_soulignee_en_entier_comme_conseil() {
        let wb = classeur(&[&["Nom", "Ville"], &["Ana", "Lyon"], &["Ana", "Lyon"]]);
        let remarques = wb.relire();
        let cellules = wb.cellules_signalees(&remarques);
        assert_eq!(
            cellules,
            vec![
                CelluleSignalee {
                    feuille: 0,
                    cellule: CellRef::new(2, 0),
                    grave: false
                },
                CelluleSignalee {
                    feuille: 0,
                    cellule: CellRef::new(2, 1),
                    grave: false
                },
            ]
        );
        // Une remarque grave sur la même cellule l'emporte sur le conseil.
        let mut avec_erreur = remarques.clone();
        avec_erreur.push(Remarque::NombreEnTexte {
            feuille: 0,
            cellule: CellRef::new(2, 1),
        });
        let c = wb.cellules_signalees(&avec_erreur);
        assert_eq!(c.len(), 2);
        assert!(c[1].grave && !c[0].grave);
        // Feuille disparue : ignorée sans paniquer.
        let fantome = [Remarque::LigneEnDouble {
            feuille: 9,
            ligne: 1,
            premiere: 0,
        }];
        assert!(wb.cellules_signalees(&fantome).is_empty());
    }

    #[test]
    fn la_relecture_discrete_se_tait_sur_un_tres_grand_classeur() {
        let mut wb = Workbook::new();
        let cote = (SEUIL_RELECTURE_DISCRETE as f64).sqrt() as u32 + 2;
        for r in 0..cote {
            for c in 0..cote {
                wb.set_input(0, CellRef::new(r, c), "1");
            }
        }
        assert!(wb.relecture_discrete().is_none());
        // « Relire le classeur… » à la demande fonctionne toujours.
        let _ = wb.relire();
    }

    #[test]
    fn total_incomplet_signale_puis_corrige() {
        let mut wb = classeur(&[
            &["Dépense", "Montant"],
            &["Loyer", "700"],
            &["Courses", "250"],
            &["Essence", "60"],
            &["Total", "=SOMME(B2:B3)"],
        ]);
        let r = wb.relire();
        assert_eq!(
            r,
            vec![Remarque::TotalIncomplet {
                feuille: 0,
                cellule: CellRef::new(4, 1),
                oubliees: vec![CellRef::new(3, 1)],
                attendue: "=SOMME(B2:B4)".into(),
                place: PlaceOubli::Fin,
            }]
        );
        assert!(r[0].grave() && r[0].corrigeable());
        // La valeur oubliée est soulignée avec le total.
        let s = wb.cellules_signalees(&r);
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|c| c.grave));
        assert!(wb.corriger(&r[0]));
        assert_eq!(wb.value(0, CellRef::new(4, 1)), Value::Number(1010.0));
        assert!(wb.relire().is_empty());
        // Déjà corrigée : rien à refaire.
        assert!(!wb.corriger(&r[0]));
        assert_eq!(wb.corriger_tout(&r), 0);
    }

    #[test]
    fn total_qui_compte_la_ligne_d_a_cote_signale_et_corrige() {
        let mut wb = classeur(&[
            &["Janvier", "700", "300", "=SOMME(B1:C1)"],
            &["Février", "700", "280", "=SOMME(B1:C1)"],
            &["Mars", "700", "310", "=SOMME(B3:C3)"],
        ]);
        let r = wb.relire();
        // Une seule remarque, la plus précise (pas aussi « formule incohérente »).
        assert_eq!(
            r,
            vec![Remarque::TotalDecale {
                feuille: 0,
                cellule: CellRef::new(1, 3),
                en_ligne: true,
                visee: 0,
                bonne: 1,
                attendue: "=SOMME(B2:C2)".into()
            }]
        );
        assert!(r[0].grave() && r[0].corrigeable());
        assert_eq!(wb.value(0, CellRef::new(1, 3)), Value::Number(1000.0));
        assert!(wb.corriger(&r[0]));
        assert_eq!(wb.value(0, CellRef::new(1, 3)), Value::Number(980.0));
        assert!(wb.relire().is_empty());
        // Déjà corrigé : rien ne bouge.
        assert!(!wb.corriger(&r[0]));
    }

    #[test]
    fn total_decale_en_fin_de_liste_corrige_avec_tout() {
        let mut wb = classeur(&[
            &["1", "2", "=A1+B1"],
            &["3", "4", "=A2+B2"],
            &["5", "6", "=A3+B3"],
            &["7", "8", "=A3+B3"],
            &["'12", "", ""],
        ]);
        let r = wb.relire();
        assert_eq!(r.len(), 2);
        assert_eq!(wb.corriger_tout(&r), 2);
        assert_eq!(wb.input(0, CellRef::new(3, 2)), "=A4+B4");
        assert!(wb.relire().is_empty());
    }
}
