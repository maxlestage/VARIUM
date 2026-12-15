//! Module Classeur : une feuille de calcul à la manière de LibreOffice Calc et de
//! Numbers. Grille, barre de formule, feuilles, formats, tri, recopie, graphiques,
//! exports XLSX / ODS / CSV. Le calcul vient du moteur `varium-calc`.

// iPadOS : sélecteur de documents d'UIKit, même interface que rfd.
#[cfg(target_os = "ios")]
use crate::ios::rfd;
use crate::labels;
use crate::tr::{n_, tr};
use std::path::PathBuf;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use varium_calc::{
    Answer, BinOp, CalcError, CellFormat, CellRef, Clip, ColumnFilter, CompareOp, CondFormat,
    CondRule, CondStyle, ErrorCause, FilterCondition, FormulaNode, FunctionCategory, FunctionInfo,
    HAlign, NumberFormat, Operation, PasteOptions, PasteWhat, PivotAgg, PivotCell, PivotError,
    PivotField, PivotFilter, PivotGroup, PivotTable, PivotValue, PlaceOubli, QuestionError,
    QuickFormat, QuickTotal, Range, Remarque, TotalProlonge, Value, Workbook,
};
use varium_calc::{ColonnePresentee, FormatPresente, GenreSuite, SuiteDuTotal, TableauComplete};
use varium_calc::{Dependant, Explication, Impact, NatureChangement, Repere, SourceChangee};

use crate::io::{Event, Io, OpenKind};

// Valeur cible, Solveur, prévision, anomalies (sous-module, fichier voisin).
#[path = "calc_analyse.rs"]
mod analyse;
// « Garde-fou des totaux » (sous-module, fichier voisin).
#[path = "calc_garde.rs"]
mod garde;
// « La facture qui se numérote » (sous-module, fichier voisin).
#[path = "calc_numero.rs"]
mod numero;

pub const STORAGE_KEY: &str = "varium.calc";
/// Clé d'enregistrement des questions fréquentes (« Poser une question »).
pub const QUESTIONS_KEY: &str = "varium.calc.questions";
/// Clé d'enregistrement du réglage « Le classeur se relit tout seul ».
pub const RELECTURE_KEY: &str = "varium.calc.relecture_discrete";
/// Clé d'enregistrement du réglage « Le total suit la liste ».
pub const TOTAL_SUIT_KEY: &str = "varium.calc.total_suit";
/// Clé d'enregistrement du réglage « La colonne se présente ».
pub const COLONNE_PRESENTE_KEY: &str = "varium.calc.colonne_presente";
pub const TABLEAU_COMPLETE_KEY: &str = "varium.calc.tableau_complete";
/// Délai de calme après une modification avant la relecture discrète (secondes) :
/// on ne souligne pas une cellule pendant qu'on est encore en train de taper.
const RELECTURE_DELAI: f64 = 0.8;
/// Nombre de questions fréquentes retenues.
const MAX_QUESTIONS: usize = 12;
const ROW_H: f32 = 24.0;
const HEAD_W: f32 = 46.0;
const DEFAULT_W: f32 = 96.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ChartKind {
    Barres,
    BarresH,
    Empilees,
    Courbes,
    Aires,
    Nuage,
    Secteurs,
    Anneau,
    /// Planning : tâche, début, fin.
    Gantt,
}

impl ChartKind {
    const ALL: [ChartKind; 9] = [
        ChartKind::Barres,
        ChartKind::BarresH,
        ChartKind::Empilees,
        ChartKind::Courbes,
        ChartKind::Aires,
        ChartKind::Nuage,
        ChartKind::Secteurs,
        ChartKind::Anneau,
        ChartKind::Gantt,
    ];

    /// Nom enregistré dans la feuille (voir `SheetChart`).
    fn key(self) -> &'static str {
        match self {
            ChartKind::Barres => "barres",
            ChartKind::BarresH => "barres-h",
            ChartKind::Empilees => "empilees",
            ChartKind::Courbes => "courbes",
            ChartKind::Aires => "aires",
            ChartKind::Nuage => "nuage",
            ChartKind::Secteurs => "secteurs",
            ChartKind::Anneau => "anneau",
            ChartKind::Gantt => "gantt",
        }
    }

    fn from_key(k: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.key() == k)
            .unwrap_or(ChartKind::Barres)
    }

    fn label(self) -> &'static str {
        match self {
            ChartKind::Barres => tr("Histogramme"),
            ChartKind::BarresH => tr("Barres horizontales"),
            ChartKind::Empilees => tr("Barres empilées"),
            ChartKind::Courbes => tr("Courbes"),
            ChartKind::Aires => tr("Aires"),
            ChartKind::Nuage => tr("Nuage de points"),
            ChartKind::Secteurs => tr("Secteurs"),
            ChartKind::Anneau => tr("Anneau"),
            ChartKind::Gantt => tr("Gantt"),
        }
    }
}

struct Chart {
    kind: ChartKind,
    sheet: usize,
    range: Range,
}

/// Les commandes du Classeur, communes aux menus egui, à la barre native de macOS
/// et au clavier.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CalcAction {
    New,
    Sample,
    Open,
    Save,
    SaveAs,
    ExportXlsx,
    ExportOds,
    ExportCsv,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Clear,
    SelectAll,
    FillDown,
    FillRight,
    FreezeRow,
    FreezeCol,
    FreezeHere,
    Unfreeze,
    InsertRow,
    InsertCol,
    DeleteRow,
    DeleteCol,
    NewSheet,
    Chart,
    Functions,
    Number(NumberFormat),
    Bold,
    Italic,
    /// Couleur de fond : indice dans `FILLS`.
    Fill(usize),
    CondFormat,
    SortAsc,
    SortDesc,
    AutoSum,
    /// Remplissage instantané (Ctrl+E).
    FlashFill,
    /// Collage spécial (Ctrl+Maj+V).
    PasteSpecial,
    /// Filtre automatique : pose ou retire (Ctrl+Maj+L).
    AutoFilter,
    /// Assistant de formule (Maj+F3).
    FormulaWizard,
    /// Poser une question en langage simple (Ctrl+Maj+Q).
    AskQuestion,
    /// « Relire le classeur » : contrôle avant envoi.
    Relire,
    /// « Le classeur se relit tout seul » : relecture discrète (bascule).
    RelectureDiscrete,
    /// « Le total suit la liste » : prolonger les totaux (bascule).
    TotalSuitListe,
    /// « La colonne se présente » : format et formule proposés (bascule).
    ColonnePresente,
    /// « Le tableau se complète » : ligne de total et en-tête figé proposés (bascule).
    TableauComplete,
    /// Analyse rapide de la sélection (Ctrl+Q).
    QuickAnalysis,
    /// Mettre sous forme de tableau.
    FormatAsTable,
    /// Formules en clair : info-bulle au survol (bascule).
    ExplainFormulas,
    /// Galerie « Nouveau depuis un modèle ».
    NewFromTemplate,
    /// Tableau croisé dynamique de la zone active.
    Pivot,
    /// Actualiser les tableaux croisés du classeur.
    RefreshPivots,
    /// Questions fréquentes (boîte « Poser une question »).
    RecentQuestions,
    /// Importer un relevé bancaire (CSV, OFX, QIF).
    ImportBank,
    /// Règles de classement des opérations bancaires.
    BankRules,
    /// Planning de Gantt de la zone active.
    Gantt,
    /// Table des taux de change (`DEVISE`).
    ExchangeRates,
    /// Renvoyer le texte à la ligne (bascule).
    WrapText,
    /// Hauteur des lignes ajustée au contenu.
    AutoFitRows,
    /// « Valeur cible… » : changer une cellule pour qu'une formule donne un résultat.
    GoalSeek,
    /// « Solveur… » : optimiser sous contraintes.
    Solver,
    /// « Feuille de prévision… ».
    ForecastSheet,
    /// « Anomalies et doublons… ».
    Anomalies,
    /// « Pourquoi cette valeur a changé ? » pour la cellule active.
    Pourquoi,
    /// Prendre les valeurs actuelles comme nouveau point de comparaison.
    NouveauRepere,
    /// « Qui dépend de moi ? » pour la cellule active.
    QuiDepend,
    /// « Garde-fou sur la cellule… » pour la cellule active.
    GardeFou,
    /// « Garde-fous suggérés… » : ceux que Varium devine.
    GardesDevines,
}

impl CalcAction {
    /// Les actions qu'un champ de texte en cours d'édition traite lui-même.
    fn is_editing(self) -> bool {
        matches!(
            self,
            CalcAction::Undo
                | CalcAction::Redo
                | CalcAction::Cut
                | CalcAction::Copy
                | CalcAction::Paste
                | CalcAction::Clear
                | CalcAction::SelectAll
                | CalcAction::Bold
                | CalcAction::Italic
                | CalcAction::FillDown
        )
    }
}

const NUMBER_FORMATS: [(&str, NumberFormat); 6] = [
    (n_("Standard"), NumberFormat::General),
    (n_("Nombre 0,00"), NumberFormat::Number(2)),
    (n_("Monétaire (€)"), NumberFormat::Currency(2)),
    (n_("Pourcentage"), NumberFormat::Percent(1)),
    (n_("Date"), NumberFormat::Date),
    (n_("Texte"), NumberFormat::Text),
];

pub struct CalcApp {
    wb: Workbook,
    sheet: usize,
    cur: CellRef,
    anchor: CellRef,
    /// Saisie en cours dans la cellule active (ou la barre de formule).
    edit: Option<String>,
    focus_edit: bool,
    clip: Option<varium_calc::Clip>,
    undo: Vec<Workbook>,
    redo: Vec<Workbook>,
    path: Option<PathBuf>,
    io: Io,
    toast: Option<(String, f64, bool)>,
    chart: Option<Chart>,
    functions_open: bool,
    /// Zoom de la grille (pincement, Ctrl + molette).
    zoom: f32,
    /// Décalage de la grille à l'image précédente (le zoom suit les doigts).
    grid_offset: Vec2,
    function_filter: String,
    rename: Option<(usize, String)>,
    dragging_col: Option<(u32, f32)>,
    /// Identifiant de la grille : elle reçoit le clavier quand elle a le focus.
    grid_id: Option<egui::Id>,
    /// Boîte « Mise en forme conditionnelle » ouverte.
    cond_dialog: Option<CondDialog>,
    /// Dernière action du clavier ou du menu natif, pour ne pas la doubler.
    last_act: Option<(CalcAction, f64)>,
    /// Les menus sont dans la barre native de macOS (pas de barre dans la fenêtre).
    pub native_menu: bool,
    /// Remplissage instantané proposé (aperçu en gris).
    flash: Option<FlashPreview>,
    /// Saisie semi-automatique : longueur du texte à l'image précédente
    /// (on ne complète pas après un effacement).
    ac_prev_len: usize,
    /// Saisie semi-automatique : la valeur proposée (suffixe en gris).
    completion: Option<String>,
    /// Liste des fonctions proposées pendant la saisie d'une formule.
    fx_popup: FxPopup,
    /// Collage demandé au système (Ctrl+V du menu, Ctrl+Maj+V) : spécial ou
    /// non, et quand.
    paste_request: Option<(bool, f64)>,
    /// Boîte « Collage spécial ».
    paste_dialog: Option<PasteDialog>,
    /// Analyse rapide ouverte.
    qa: Option<QuickAnalysisState>,
    /// Aperçu de l'analyse rapide : le classeur tel qu'il serait.
    qa_preview: Option<(QaChoice, Workbook)>,
    /// Menu d'un bouton de filtre ouvert.
    filter_popup: Option<FilterPopup>,
    /// Assistant de formule ouvert.
    wizard: Option<Wizard>,
    /// Boîte « Poser une question ».
    question: Option<QuestionDialog>,
    /// Fenêtre « Relire le classeur » (remarques relevées).
    relecture: Option<Vec<Remarque>>,
    /// « Le classeur se relit tout seul » : pastille et soulignement ondulé.
    discrete: RelectureDiscrete,
    /// « Le total suit la liste » : une valeur ajoutée au bout d'une colonne
    /// rejoint le total placé dessous.
    total_suit: bool,
    /// « La colonne se présente » : réglage, et proposition affichée.
    colonne_presente: bool,
    presente: Option<ColonnePresentee>,
    /// « Le tableau se complète » : réglage, proposition affichée, tableaux
    /// refusés pendant la séance (feuille, ligne d'en-tête, première colonne)
    /// et nombre de lignes que montre la grille.
    tableau_complete: bool,
    complete: Option<TableauComplete>,
    completes_refuses: std::collections::HashSet<(usize, u32, u32)>,
    /// « Le total qui se nomme » : lignes proposées sous un total.
    suite: Option<SuiteDuTotal>,
    suites_refusees: std::collections::HashSet<(usize, u32, u32)>,
    lignes_visibles: u32,
    /// Info-bulle « formule en clair » au survol des cellules.
    explain_formulas: bool,
    /// Heure de l'image en cours (secondes).
    now: f64,
    /// Galerie des modèles ouverte.
    templates_open: bool,
    /// Boîte « Tableau croisé dynamique ».
    pivot: Option<PivotDialog>,
    /// Questions posées et leur nombre, les plus fréquentes d'abord.
    questions: Vec<(String, u32)>,
    /// Relevé bancaire choisi dans le dialogue de fichier (nom, texte).
    bank_inbox: BankInbox,
    /// Boîte « Règles de catégories ».
    rules_dialog: Option<Vec<varium_calc::CategoryRule>>,
    /// Boîte « Taux de change ».
    rates_dialog: Option<RatesDialog>,
    /// Ligne dont on change la hauteur en glissant son bord.
    dragging_row: Option<u32>,
    /// Boîte « Valeur cible ».
    valeur_cible: Option<analyse::ValeurCible>,
    /// Boîte « Solveur ».
    solveur: Option<analyse::Solveur>,
    /// Boîte « Feuille de prévision ».
    prevision: Option<analyse::Prevision>,
    /// Fenêtre « Anomalies et doublons ».
    anomalies: Option<analyse::Anomalies>,
    /// Faire défiler la grille jusqu'à la cellule active à la prochaine image.
    voir_cellule: bool,
    /// « Pourquoi cette valeur a changé ? » : le classeur tel qu'il était à
    /// l'ouverture (ou au dernier « Repartir d'ici »).
    repere: Repere,
    /// Fenêtre ouverte : l'explication et la génération du classeur expliquée.
    pourquoi: Option<(Explication, u64)>,
    /// Fenêtre « Qui dépend de moi ? ».
    qui_depend: Option<QuiDepend>,
    /// Aperçu de la saisie en cours dans la barre d'état : (feuille, cellule,
    /// saisie, génération) → impact simulé.
    apercu_impact: Option<(CleApercu, Option<Impact>)>,
    /// Garde-fous que la saisie en cours franchirait (calculés avec l'aperçu).
    apercu_gardes: Vec<varium_calc::AlerteGarde>,
    /// Fenêtre « Garde-fou ».
    garde_dlg: Option<garde::GardeDlg>,
    /// Garde-fous franchis en ce moment (cache).
    franchis: garde::GardesFranchis,
    /// Garde-fous que Varium propose d'épingler (cache), et « ne plus proposer ».
    devines: garde::GardesDevines,
    /// « La facture qui se numérote » : registre des numéros et proposition.
    numeros: numero::NumeroFacture,
}

/// Ce pour quoi l'aperçu de saisie a été calculé : feuille, cellule, saisie, génération.
type CleApercu = (usize, CellRef, String, u64);

/// État de la fenêtre « Qui dépend de moi ? ».
struct QuiDepend {
    /// Valeur essayée (au départ, la saisie actuelle de la cellule).
    essai: String,
    /// Impact calculé et ce pour quoi il l'a été (saisie essayée, génération).
    impact: Impact,
    cle: (String, u64),
    /// Donner le focus au champ d'essai à l'ouverture.
    focus: bool,
}

impl CalcApp {
    pub fn new(storage: Option<&dyn eframe::Storage>) -> Self {
        let wb = storage
            .and_then(|s| eframe::get_value::<Workbook>(s, STORAGE_KEY))
            .unwrap_or_else(Workbook::sample);
        Self {
            wb,
            sheet: 0,
            cur: CellRef::new(0, 0),
            anchor: CellRef::new(0, 0),
            edit: None,
            focus_edit: false,
            clip: None,
            undo: Vec::new(),
            redo: Vec::new(),
            path: None,
            io: Io::default(),
            toast: None,
            chart: None,
            functions_open: false,
            zoom: 1.0,
            grid_offset: Vec2::ZERO,
            function_filter: String::new(),
            rename: None,
            dragging_col: None,
            grid_id: None,
            cond_dialog: None,
            last_act: None,
            native_menu: false,
            flash: None,
            ac_prev_len: 0,
            completion: None,
            fx_popup: FxPopup::default(),
            paste_request: None,
            paste_dialog: None,
            qa: None,
            qa_preview: None,
            filter_popup: None,
            wizard: None,
            question: None,
            relecture: None,
            discrete: RelectureDiscrete {
                active: storage
                    .and_then(|s| eframe::get_value::<bool>(s, RELECTURE_KEY))
                    .unwrap_or(true),
                ..RelectureDiscrete::default()
            },
            total_suit: storage
                .and_then(|s| eframe::get_value::<bool>(s, TOTAL_SUIT_KEY))
                .unwrap_or(true),
            colonne_presente: storage
                .and_then(|s| eframe::get_value::<bool>(s, COLONNE_PRESENTE_KEY))
                .unwrap_or(true),
            presente: None,
            tableau_complete: storage
                .and_then(|s| eframe::get_value::<bool>(s, TABLEAU_COMPLETE_KEY))
                .unwrap_or(true),
            complete: None,
            completes_refuses: Default::default(),
            suite: None,
            suites_refusees: Default::default(),
            lignes_visibles: 30,
            explain_formulas: true,
            now: 0.0,
            templates_open: false,
            pivot: None,
            questions: storage
                .and_then(|s| eframe::get_value::<Vec<(String, u32)>>(s, QUESTIONS_KEY))
                .unwrap_or_default(),
            bank_inbox: Arc::default(),
            rules_dialog: None,
            rates_dialog: None,
            dragging_row: None,
            valeur_cible: None,
            solveur: None,
            prevision: None,
            anomalies: None,
            voir_cellule: false,
            repere: Repere::default(),
            pourquoi: None,
            qui_depend: None,
            apercu_impact: None,
            apercu_gardes: Vec::new(),
            garde_dlg: None,
            franchis: garde::GardesFranchis::default(),
            devines: garde::GardesDevines::default(),
            numeros: numero::NumeroFacture::charger(storage),
        }
        .avec_repere()
    }

    /// Prend le repère de « Pourquoi cette valeur a changé ? » au démarrage.
    fn avec_repere(mut self) -> Self {
        self.repere = self.wb.repere();
        self
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, &self.wb);
        eframe::set_value(storage, QUESTIONS_KEY, &self.questions);
        eframe::set_value(storage, RELECTURE_KEY, &self.discrete.active);
        eframe::set_value(storage, TOTAL_SUIT_KEY, &self.total_suit);
        eframe::set_value(storage, COLONNE_PRESENTE_KEY, &self.colonne_presente);
        eframe::set_value(storage, TABLEAU_COMPLETE_KEY, &self.tableau_complete);
        eframe::set_value(storage, numero::FACTURES_KEY, &self.numeros.registre);
    }

    pub fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.wb.title.clone());
        trf!("{name} — Varium Classeur", name)
    }

    fn selection(&self) -> Range {
        Range::new(self.anchor, self.cur)
    }

    fn snapshot(&mut self) {
        self.undo.push(self.wb.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn notify(&mut self, ctx: &egui::Context, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time), error));
    }

    fn sheet_count(&self) -> usize {
        self.wb.sheets.len().max(1)
    }

    fn col_width(&self, col: u32) -> f32 {
        self.wb
            .sheets
            .get(self.sheet)
            .and_then(|s| s.col_widths.get(&col).copied())
            .unwrap_or(DEFAULT_W)
    }

    // ---------------- Saisie ----------------

    fn start_edit(&mut self, initial: Option<String>) {
        let text = initial.unwrap_or_else(|| self.wb.input(self.sheet, self.cur).to_string());
        self.edit = Some(text);
        self.focus_edit = true;
    }

    fn commit(&mut self) {
        if let Some(text) = self.edit.take()
            && text != self.wb.input(self.sheet, self.cur)
        {
            let gardes_avant = self.gardes_avant_saisie();
            self.snapshot();
            if self.total_suit {
                // « Le total suit la liste » : dans la même étape d'annulation.
                let prolonges = self.wb.saisir_et_prolonger(self.sheet, self.cur, &text);
                self.annoncer_totaux(&prolonges);
            } else {
                self.wb.set_input(self.sheet, self.cur, &text);
            }
            self.annoncer_gardes(&gardes_avant);
            // Deux exemples tapés à côté d'une colonne : le remplissage
            // instantané se propose de lui-même.
            self.flash = None;
            // « La colonne se présente » : un intitulé connu propose son format.
            self.presente = None;
            if self.colonne_presente && !text.starts_with('=') {
                self.presente = self.wb.colonne_qui_se_presente(self.sheet, self.cur);
            }
            if !text.starts_with('=') && !text.trim().is_empty() && self.presente.is_none() {
                self.suggest_flash(true);
            }
            // « Le tableau se complète » : une ligne ajoutée au bout d'une liste.
            self.complete = None;
            self.suite = None;
            if self.presente.is_none() && self.flash.is_none() {
                self.proposer_completion(self.cur, true);
                // « Le total qui se nomme » : on vient d'écrire le total ou
                // un intitulé du tableau.
                if self.complete.is_none() {
                    self.proposer_suite(self.cur, false);
                }
            }
            // « La facture qui se numérote » : numéro tapé ou intitulé écrit.
            self.numero_apres_saisie();
        }
    }

    /// « Le total suit la liste » après un collage ou une recopie sur `zone` :
    /// dans la même étape d'annulation que le collage (fait juste avant).
    fn suivre_totaux(&mut self, zone: Range) {
        if self.total_suit {
            let prolonges = self.wb.prolonger_totaux_vers(self.sheet, zone);
            self.annoncer_totaux(&prolonges);
        }
    }

    /// Annonce les totaux prolongés par « Le total suit la liste ».
    fn annoncer_totaux(&mut self, prolonges: &[TotalProlonge]) {
        let Some(premier) = prolonges.first() else {
            return;
        };
        let cellule = premier.cellule.to_string();
        let formule = premier.apres.clone();
        let msg = if prolonges.len() == 1 {
            trf!(
                "Le total {cellule} suit la liste : {formule} (Ctrl+Z pour annuler)",
                cellule,
                formule
            )
        } else {
            let n = prolonges.len();
            trf!(
                "{n} totaux suivent la liste, dont {cellule} : {formule} (Ctrl+Z pour annuler)",
                n,
                cellule,
                formule
            )
        };
        self.toast = Some((msg, self.now, false));
    }

    fn move_by(&mut self, dr: i64, dc: i64, extend: bool) {
        let mut r = (self.cur.row as i64 + dr).clamp(0, 100_000) as u32;
        let c = (self.cur.col as i64 + dc).clamp(0, 16_383) as u32;
        // Les lignes masquées par un filtre sont sautées.
        if dr != 0 {
            let hidden = self.wb.filtered_rows(self.sheet);
            while hidden.contains(&r) {
                let next = r as i64 + dr.signum();
                if !(0..=100_000).contains(&next) {
                    break;
                }
                r = next as u32;
            }
        }
        self.cur = CellRef::new(r, c);
        if !extend {
            self.anchor = self.cur;
        }
    }

    fn clear_selection(&mut self) {
        self.snapshot();
        let r = self.selection();
        for row in r.start.row..=r.end.row {
            for col in r.start.col..=r.end.col {
                self.wb.set_input(self.sheet, CellRef::new(row, col), "");
            }
        }
    }

    fn update_format(&mut self, f: impl Fn(&mut CellFormat)) {
        self.snapshot();
        let r = self.selection();
        for row in r.start.row..=r.end.row {
            for col in r.start.col..=r.end.col {
                let at = CellRef::new(row, col);
                let mut fmt = self.wb.format(self.sheet, at);
                f(&mut fmt);
                self.wb.set_format(self.sheet, at, fmt);
            }
        }
    }

    fn copy(&mut self, ctx: &egui::Context) {
        let r = self.selection();
        self.clip = Some(self.wb.copy_range(self.sheet, r));
        // Le texte aussi, pour coller ailleurs (tableur, traitement de texte).
        let mut tsv = String::new();
        for row in r.start.row..=r.end.row {
            let line: Vec<String> = (r.start.col..=r.end.col)
                .map(|col| self.wb.display(self.sheet, CellRef::new(row, col)))
                .collect();
            tsv.push_str(&line.join("\t"));
            tsv.push('\n');
        }
        ctx.copy_text(tsv);
    }

    fn paste_internal(&mut self) {
        if let Some(clip) = &self.clip {
            let clip = clip.clone();
            self.snapshot();
            self.wb.paste(self.sheet, self.cur, &clip);
            let fin = self
                .cur
                .offset(i64::from(clip.rows) - 1, i64::from(clip.cols) - 1)
                .unwrap_or(self.cur);
            self.suivre_totaux(Range {
                start: self.cur,
                end: fin,
            });
        }
    }

    fn stats(&self) -> (f64, usize, usize, f64, f64) {
        // (somme, nombre de nombres, nombre de cellules non vides, min, max)
        let r = self.selection();
        let mut sum = 0.0;
        let mut n = 0;
        let mut filled = 0;
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        let cells = (r.end.row - r.start.row + 1) as u64 * (r.end.col - r.start.col + 1) as u64;
        if cells > 200_000 {
            return (0.0, 0, 0, 0.0, 0.0);
        }
        for row in r.start.row..=r.end.row {
            for col in r.start.col..=r.end.col {
                match self.wb.value(self.sheet, CellRef::new(row, col)) {
                    Value::Number(x) => {
                        sum += x;
                        n += 1;
                        filled += 1;
                        min = min.min(x);
                        max = max.max(x);
                    }
                    Value::Empty => {}
                    _ => filled += 1,
                }
            }
        }
        (sum, n, filled, min, max)
    }

    // ---------------- Fichiers ----------------

    fn handle_io(&mut self, ctx: &egui::Context) {
        for ev in self.io.drain() {
            match ev {
                Event::Opened {
                    kind: OpenKind::Workbook,
                    name,
                    content,
                    path,
                } => {
                    let lower = name.to_lowercase();
                    let title = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                    // Les fichiers Excel et OpenDocument sont importés : « Enregistrer »
                    // proposera ensuite un classeur Varium.
                    let lang = crate::tr::lang();
                    let res = if lower.ends_with(".ofx")
                        || lower.ends_with(".qfx")
                        || lower.ends_with(".qif")
                    {
                        Workbook::from_bank_statement(title, &content, lang).map(|w| (w, None))
                    } else if lower.ends_with(".xlsx") || lower.ends_with(".xlsm") {
                        Workbook::from_xlsx(title, &file_bytes(path.as_deref(), &content))
                            .map(|w| (w, None))
                    } else if lower.ends_with(".ods") {
                        Workbook::from_ods(title, &file_bytes(path.as_deref(), &content))
                            .map(|w| (w, None))
                    } else if lower.ends_with(".csv")
                        || lower.ends_with(".tsv")
                        || lower.ends_with(".txt")
                    {
                        Workbook::from_csv(title, &content).map(|w| (w, None))
                    } else {
                        Workbook::from_json(&content).map(|w| (w, path))
                    };
                    match res {
                        Ok((wb, path)) => {
                            self.snapshot();
                            self.wb = wb;
                            self.path = path;
                            self.after_load();
                            self.notify(ctx, trf!("« {name} » ouvert", name), false);
                        }
                        Err(e) => self.notify(ctx, varium_calc::message_in(lang, &e), true),
                    }
                }
                Event::Opened { .. } => {}
                Event::Saved { path, project } => {
                    if project {
                        self.path = Some(path.clone());
                        // « La facture qui se numérote » : le numéro est retenu.
                        self.retenir_numero();
                    }
                    self.notify(
                        ctx,
                        trf!("Enregistré : {path}", path = path.display()),
                        false,
                    );
                }
                Event::Info(m) => self.notify(ctx, m, false),
                Event::Error(e) => self.notify(ctx, e, true),
            }
        }
    }

    fn stem(&self) -> String {
        let s: String = self
            .wb
            .title
            .trim()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let s = s.trim_matches('-').to_string();
        if s.is_empty() { "classeur".into() } else { s }
    }

    fn save_file(&mut self, ctx: &egui::Context, as_new: bool) {
        let json = self.wb.to_json().into_bytes();
        match (&self.path, as_new) {
            (Some(p), false) => self.io.write_to(ctx, p.clone(), json),
            _ => self.io.save(
                ctx,
                format!("{}.varium-calc.json", self.stem()),
                "application/json",
                json,
                true,
            ),
        }
    }

    fn export(&mut self, ctx: &egui::Context, kind: &str) {
        let stem = self.stem();
        let (name, mime, bytes) = match kind {
            "xlsx" => (
                format!("{stem}.xlsx"),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                self.wb.to_xlsx(),
            ),
            "ods" => (
                format!("{stem}.ods"),
                "application/vnd.oasis.opendocument.spreadsheet",
                self.wb.to_ods(),
            ),
            _ => (
                format!("{stem}.csv"),
                "text/csv",
                self.wb.to_csv(self.sheet).into_bytes(),
            ),
        };
        self.io.save(ctx, name, mime, bytes, false);
    }

    // ---------------- Interface ----------------

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|i| i.time);
        self.handle_io(&ctx);
        self.relecture_discrete(&ctx);
        // La touche Entrée qui valide une saisie ne doit pas aussi déplacer la sélection.
        let was_editing = self.edit.is_some();
        if self.sheet >= self.sheet_count() {
            self.sheet = 0;
        }

        // Fenêtre étroite (iPad en portrait, Split View) : menus dans « ☰ », barre
        // d'outils en bas (comme Numbers), panneaux en tiroirs.
        let etroit = crate::tactile::etroit(&ctx);
        let tiroirs = crate::tactile::tiroirs(&ctx);
        if !self.native_menu {
            egui::Panel::top("calc-menu").show(ui, |ui| {
                ui.add_space(2.0);
                if etroit {
                    ui.horizontal(|ui| {
                        ui.menu_button(RichText::new("☰").size(20.0), |ui| self.menus(ui));
                        ui.label(RichText::new(self.wb.title.as_str()).strong());
                    });
                } else {
                    egui::MenuBar::new().ui(ui, |ui| self.menus(ui));
                }
            });
        }
        if !etroit {
            egui::Panel::top("calc-tools").show(ui, |ui| {
                ui.add_space(3.0);
                self.toolbar(ui);
                ui.add_space(3.0);
            });
        }
        egui::Panel::top("calc-formula").show(ui, |ui| {
            ui.add_space(3.0);
            self.formula_bar(ui);
            ui.add_space(3.0);
        });
        if etroit {
            egui::Panel::bottom("calc-tools-bas").show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("calc-tools-bas")
                    .show(ui, |ui| {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| self.toolbar(ui));
                        ui.add_space(2.0);
                    });
            });
        }
        egui::Panel::bottom("calc-status").show(ui, |ui| {
            ui.add_space(2.0);
            egui::ScrollArea::horizontal()
                .id_salt("calc-status")
                .show(ui, |ui| self.status(ui));
        });
        egui::Panel::bottom("calc-sheets").show(ui, |ui| {
            ui.add_space(2.0);
            egui::ScrollArea::horizontal()
                .id_salt("calc-sheets")
                .show(ui, |ui| self.sheet_tabs(ui));
            ui.add_space(2.0);
        });
        if tiroirs {
            if self.chart.is_some() {
                let mut ouvert = true;
                crate::tactile::tiroir(
                    &ctx,
                    "calc-chart",
                    tr("Graphique"),
                    &mut ouvert,
                    true,
                    |ui| self.chart_panel(ui),
                );
                if !ouvert {
                    self.chart = None;
                }
            }
            if self.functions_open {
                let mut ouvert = true;
                crate::tactile::tiroir(
                    &ctx,
                    "calc-fx",
                    tr("Liste des fonctions"),
                    &mut ouvert,
                    false,
                    |ui| self.functions_panel(ui),
                );
                self.functions_open &= ouvert;
            }
        } else {
            if self.chart.is_some() {
                egui::Panel::right("calc-chart")
                    .resizable(true)
                    .default_size(380.0)
                    .size_range(260.0..=700.0)
                    .show(ui, |ui| self.chart_panel(ui));
            }
            if self.functions_open {
                egui::Panel::right("calc-fx")
                    .resizable(true)
                    .default_size(300.0)
                    .show(ui, |ui| self.functions_panel(ui));
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.grid(ui));

        let dialogs = self.cond_dialog.is_some()
            || self.paste_dialog.is_some()
            || self.filter_popup.is_some()
            || self.pivot.is_some()
            || self.rules_dialog.is_some()
            || self.rates_dialog.is_some()
            || self.analyse_ouverte();
        if !was_editing && !dialogs {
            self.keys(&ctx);
        }
        self.cond_dialog_ui(&ctx);
        self.paste_dialog_ui(&ctx);
        self.filter_popup_ui(&ctx);
        self.quick_analysis_ui(&ctx);
        self.wizard_ui(&ctx);
        self.question_ui(&ctx);
        self.relecture_ui(&ctx);
        self.pourquoi_ui(&ctx);
        self.qui_depend_ui(&ctx);
        self.garde_ui(&ctx);
        self.templates_ui(&ctx);
        self.pivot_ui(&ctx);
        self.rules_ui(&ctx);
        self.rates_ui(&ctx);
        self.analyse_ui(&ctx);
        let picked = self
            .bank_inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((name, text)) = picked {
            self.import_bank_text(&ctx, &name, &text);
        }
        self.flash_hint_ui(&ctx);
        self.presente_ui(&ctx);
        self.complete_ui(&ctx);
        self.suite_ui(&ctx);
        self.numero_ui(&ctx);
        // Le système n'a rien donné à coller : la copie interne, s'il y en a une.
        if let Some((special, t)) = self.paste_request
            && self.now - t > 0.6
        {
            self.paste_request = None;
            if let Some(clip) = self.clip.clone() {
                if special {
                    self.paste_dialog = Some(PasteDialog {
                        clip,
                        opts: PasteOptions::default(),
                        external: false,
                    });
                } else {
                    self.paste_internal();
                }
            }
        }
        self.toast_ui(&ctx);
    }

    /// Le menu d'une cellule ou d'un en-tête (clic droit, appui long au doigt).
    fn menu_cellule(&mut self, ui: &mut egui::Ui) -> Option<CalcAction> {
        use CalcAction as A;
        // Au doigt, sans clavier : la saisie s'ouvre aussi d'ici (comme le double appui).
        if crate::tactile::actif()
            && self.edit.is_none()
            && ui.button(tr("Modifier la cellule")).clicked()
        {
            self.anchor = self.cur;
            self.start_edit(None);
            ui.close();
            return None;
        }
        let mut choisie = None;
        let mut item = |ui: &mut egui::Ui, label: &str, a: CalcAction| {
            if ui.button(label).clicked() {
                choisie = Some(a);
                ui.close();
            }
        };
        item(ui, tr("Couper"), A::Cut);
        item(ui, tr("Copier"), A::Copy);
        item(ui, tr("Coller"), A::Paste);
        item(ui, tr("Collage spécial… (Ctrl+Maj+V)"), A::PasteSpecial);
        item(ui, tr("Effacer le contenu"), A::Clear);
        ui.separator();
        item(ui, tr("Ligne au-dessus"), A::InsertRow);
        item(ui, tr("Colonne à gauche"), A::InsertCol);
        item(ui, tr("Supprimer la ligne"), A::DeleteRow);
        item(ui, tr("Supprimer la colonne"), A::DeleteCol);
        ui.separator();
        item(ui, tr("Trier par ordre croissant"), A::SortAsc);
        item(ui, tr("Trier par ordre décroissant"), A::SortDesc);
        item(ui, tr("Analyse rapide… (Ctrl+Q)"), A::QuickAnalysis);
        item(ui, tr("Pourquoi cette valeur a changé ?…"), A::Pourquoi);
        item(ui, tr("Qui dépend de moi ?…"), A::QuiDepend);
        item(ui, tr("Garde-fou sur la cellule…"), A::GardeFou);
        choisie
    }

    /// La rangée d'accessoires au-dessus du clavier (mode tablette), pendant la
    /// saisie d'une cellule ou dans la barre de formule : signes des formules et
    /// fonctions courantes.
    pub fn accessoires(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.x = 4.0;
        for s in [
            "=", "(", ")", ";", ":", "$", "\"", "+", "-", "*", "/", "&", "<", ">",
        ] {
            if ui
                .add(
                    egui::Button::new(RichText::new(s).monospace().strong())
                        .min_size(Vec2::splat(crate::tactile::CIBLE)),
                )
                .clicked()
            {
                crate::tactile::taper(&ctx, s);
            }
        }
        ui.separator();
        let courantes = [
            "SOMME",
            "MOYENNE",
            "SI",
            "NB",
            "NBVAL",
            "MIN",
            "MAX",
            "ARRONDI",
            "RECHERCHEV",
            "AUJOURDHUI",
            "CONCAT",
        ];
        for f in varium_calc::functions()
            .iter()
            .filter(|f| courantes.contains(&f.fr))
        {
            if ui
                .button(RichText::new(f.fr).monospace())
                .on_hover_text(f.syntax)
                .clicked()
            {
                crate::tactile::taper(&ctx, &format!("{}(", f.fr));
            }
        }
        if ui
            .button(RichText::new("ƒx …").italics().strong())
            .on_hover_text(tr("Liste des fonctions"))
            .clicked()
        {
            self.functions_open = true;
        }
    }

    /// Un élément de menu egui qui lance une action.
    fn entry(&mut self, ui: &mut egui::Ui, label: &str, a: CalcAction) {
        self.entry_if(ui, true, label, a);
    }

    fn entry_if(&mut self, ui: &mut egui::Ui, enabled: bool, label: &str, a: CalcAction) {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            let ctx = ui.ctx().clone();
            self.perform(&ctx, a);
        }
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        use CalcAction as A;
        ui.menu_button(tr("Fichier"), |ui| {
            self.entry(ui, tr("Nouveau classeur"), A::New);
            self.entry(ui, tr("Classeur d'exemple"), A::Sample);
            self.entry(ui, tr("Nouveau depuis un modèle…"), A::NewFromTemplate);
            self.entry(ui, tr("Ouvrir… (classeur, Excel, ODS, CSV)"), A::Open);
            self.entry(ui, tr("Importer un relevé bancaire…"), A::ImportBank);
            ui.separator();
            self.entry(ui, tr("Enregistrer"), A::Save);
            self.entry(ui, tr("Enregistrer sous…"), A::SaveAs);
            ui.menu_button(tr("Exporter"), |ui| {
                self.entry(ui, tr("Excel (.xlsx)"), A::ExportXlsx);
                self.entry(ui, tr("LibreOffice Calc (.ods)"), A::ExportOds);
                self.entry(ui, tr("CSV de la feuille (.csv)"), A::ExportCsv);
            });
        });
        ui.menu_button(tr("Édition"), |ui| {
            self.entry_if(ui, !self.undo.is_empty(), tr("Annuler"), A::Undo);
            self.entry_if(ui, !self.redo.is_empty(), tr("Rétablir"), A::Redo);
            ui.separator();
            self.entry(ui, tr("Couper"), A::Cut);
            self.entry(ui, tr("Copier"), A::Copy);
            self.entry(ui, tr("Coller"), A::Paste);
            self.entry(ui, tr("Collage spécial… (Ctrl+Maj+V)"), A::PasteSpecial);
            self.entry(ui, tr("Effacer le contenu"), A::Clear);
            ui.separator();
            self.entry(ui, tr("Recopier vers le bas"), A::FillDown);
            self.entry(ui, tr("Recopier à droite"), A::FillRight);
            self.entry(ui, tr("Remplissage instantané (Ctrl+E)"), A::FlashFill);
        });
        ui.menu_button(tr("Affichage"), |ui| {
            let (fr, fc) = self.frozen();
            self.entry(ui, tr("Figer la première ligne"), A::FreezeRow);
            self.entry(ui, tr("Figer la première colonne"), A::FreezeCol);
            if ui
                .button(tr("Figer jusqu'à la cellule active"))
                .on_hover_text(tr("Les lignes au-dessus et les colonnes à gauche de la cellule active restent visibles"))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.perform(&ctx, A::FreezeHere);
            }
            self.entry_if(ui, fr > 0 || fc > 0, tr("Libérer les volets"), A::Unfreeze);
            ui.separator();
            if ui
                .checkbox(&mut self.explain_formulas, tr("Formules en clair (info-bulle)"))
                .on_hover_text(tr("Au survol d'une formule, son explication en mots simples"))
                .clicked()
            {
                ui.close();
            }
            if ui
                .checkbox(
                    &mut self.discrete.active,
                    tr("Le classeur se relit tout seul"),
                )
                .on_hover_text(tr("Après chaque modification, souligne les cellules à vérifier (erreurs, nombres en texte, formules différentes de leurs voisines…)"))
                .clicked()
            {
                ui.close();
            }
            if ui
                .checkbox(&mut self.colonne_presente, tr("La colonne se présente"))
                .on_hover_text(tr("Un intitulé connu tapé en tête de colonne (« Date », « Quantité », « Montant TTC »…) propose son format et, à côté des bonnes colonnes, la formule de chaque ligne"))
                .clicked()
            {
                self.presente = None;
                ui.close();
            }
            if ui
                .checkbox(&mut self.tableau_complete, tr("Le tableau se complète"))
                .on_hover_text(tr("Au bout d'une liste à intitulés, propose la ligne de total (sommes des montants et des quantités, moyenne des pourcentages), l'en-tête figé si la liste dépasse l'écran, puis sous le total les lignes qui le suivent (TVA et Total TTC, reste à payer, écart au budget)"))
                .clicked()
            {
                self.complete = None;
                self.suite = None;
                ui.close();
            }
            if ui
                .checkbox(&mut self.total_suit, tr("Le total suit la liste"))
                .on_hover_text(tr("Un nombre tapé au bout d'une colonne, ou juste sous son intitulé, rejoint le total placé dessous (=SOMME(B2:B40) devient =SOMME(B2:B41))"))
                .clicked()
            {
                ui.close();
            }
            ui.separator();
            crate::tr::menu(ui);
        });
        ui.menu_button(tr("Insertion"), |ui| {
            self.entry(ui, tr("Ligne au-dessus"), A::InsertRow);
            self.entry(ui, tr("Colonne à gauche"), A::InsertCol);
            ui.separator();
            self.entry(ui, tr("Supprimer la ligne"), A::DeleteRow);
            self.entry(ui, tr("Supprimer la colonne"), A::DeleteCol);
            ui.separator();
            self.entry(ui, tr("Feuille"), A::NewSheet);
            self.entry(ui, tr("Graphique de la sélection"), A::Chart);
            self.entry(ui, tr("Fonction…"), A::Functions);
            self.entry(ui, tr("Assistant de formule… (Maj+F3)"), A::FormulaWizard);
        });
        ui.menu_button(tr("Format"), |ui| {
            for (label, nf) in NUMBER_FORMATS {
                self.entry(ui, tr(label), A::Number(nf));
            }
            ui.separator();
            self.entry(ui, tr("Gras"), A::Bold);
            self.entry(ui, tr("Italique"), A::Italic);
            ui.menu_button(tr("Couleur de fond"), |ui| {
                for (i, (name, _)) in FILLS.iter().enumerate() {
                    self.entry(ui, tr(name), A::Fill(i));
                }
            });
            ui.separator();
            self.entry(ui, tr("Mise en forme conditionnelle…"), A::CondFormat);
            self.entry(ui, tr("Mettre sous forme de tableau"), A::FormatAsTable);
            ui.separator();
            self.entry(ui, tr("Renvoyer à la ligne"), A::WrapText);
            self.entry(ui, tr("Hauteur de ligne automatique"), A::AutoFitRows);
        });
        ui.menu_button(tr("Données"), |ui| {
            self.entry(ui, tr("Trier par ordre croissant"), A::SortAsc);
            self.entry(ui, tr("Trier par ordre décroissant"), A::SortDesc);
            ui.separator();
            let filtered = self
                .wb
                .sheets
                .get(self.sheet)
                .is_some_and(|s| s.auto_filter.is_some());
            self.entry(
                ui,
                if filtered {
                    tr("Retirer le filtre automatique")
                } else {
                    tr("Filtre automatique (Ctrl+Maj+L)")
                },
                A::AutoFilter,
            );
            self.entry(ui, tr("Analyse rapide… (Ctrl+Q)"), A::QuickAnalysis);
            self.entry(ui, tr("Poser une question… (Ctrl+Maj+Q)"), A::AskQuestion);
            self.entry(ui, tr("Relire le classeur…"), A::Relire);
            self.entry(ui, tr("Pourquoi cette valeur a changé ?…"), A::Pourquoi);
            self.entry(ui, tr("Qui dépend de moi ?…"), A::QuiDepend);
            self.entry(ui, tr("Garde-fou sur la cellule…"), A::GardeFou);
            self.entry(ui, tr("Garde-fous suggérés…"), A::GardesDevines);
            self.entry_if(
                ui,
                !self.questions.is_empty(),
                tr("Questions fréquentes…"),
                A::RecentQuestions,
            );
            ui.separator();
            self.entry(ui, tr("Tableau croisé dynamique…"), A::Pivot);
            self.entry_if(
                ui,
                self.wb.sheets.iter().any(|s| !s.pivots.is_empty()),
                tr("Actualiser les tableaux croisés"),
                A::RefreshPivots,
            );
            self.entry(ui, tr("Planning de Gantt"), A::Gantt);
            ui.separator();
            self.entry(ui, tr("Valeur cible…"), A::GoalSeek);
            self.entry(ui, tr("Solveur…"), A::Solver);
            self.entry(ui, tr("Feuille de prévision…"), A::ForecastSheet);
            self.entry(ui, tr("Anomalies et doublons…"), A::Anomalies);
            ui.separator();
            self.entry(ui, tr("Importer un relevé bancaire…"), A::ImportBank);
            self.entry(ui, tr("Règles de catégories…"), A::BankRules);
            self.entry(ui, tr("Taux de change…"), A::ExchangeRates);
            ui.separator();
            self.entry(ui, tr("Somme automatique"), A::AutoSum);
            self.entry(ui, tr("Remplissage instantané (Ctrl+E)"), A::FlashFill);
        });
        ui.menu_button(tr("Aide"), |ui| {
            self.entry(ui, tr("Liste des fonctions"), A::Functions);
        });
    }

    /// Lance une action des menus (egui ou barre native de macOS) ou du clavier.
    pub fn perform(&mut self, ctx: &egui::Context, a: CalcAction) {
        use CalcAction as A;
        match a {
            A::New => {
                self.snapshot();
                self.wb = Workbook::new();
                self.path = None;
                self.after_load();
            }
            A::Sample => {
                self.snapshot();
                self.wb = Workbook::sample();
                self.path = None;
                self.after_load();
            }
            A::Open => self.io.open(ctx, OpenKind::Workbook),
            A::Save => self.save_file(ctx, false),
            A::SaveAs => self.save_file(ctx, true),
            A::ExportXlsx => self.export(ctx, "xlsx"),
            A::ExportOds => self.export(ctx, "ods"),
            A::ExportCsv => self.export(ctx, "csv"),
            A::Undo => self.undo_once(),
            A::Redo => self.redo_once(),
            A::Cut => {
                self.copy(ctx);
                self.clear_selection();
            }
            A::Copy => self.copy(ctx),
            A::Paste => self.request_paste(ctx, false),
            A::PasteSpecial => self.request_paste(ctx, true),
            A::Clear => self.clear_selection(),
            A::SelectAll => {
                let (r, c) = self.wb.used_size(self.sheet);
                self.anchor = CellRef::new(0, 0);
                self.cur = CellRef::new(r.max(1) - 1, c.max(1) - 1);
            }
            A::FillDown => {
                self.snapshot();
                self.wb.fill_down(self.sheet, self.selection());
                self.suivre_totaux(self.selection());
            }
            A::FillRight => {
                self.snapshot();
                self.wb.fill_right(self.sheet, self.selection());
                self.suivre_totaux(self.selection());
            }
            A::FreezeRow => self.set_frozen(1, 0),
            A::FreezeCol => self.set_frozen(0, 1),
            A::FreezeHere => {
                let (r, c) = (self.cur.row, self.cur.col);
                self.set_frozen(r, c);
            }
            A::Unfreeze => self.set_frozen(0, 0),
            A::InsertRow => {
                self.snapshot();
                self.wb.insert_rows(self.sheet, self.cur.row, 1);
            }
            A::InsertCol => {
                self.snapshot();
                self.wb.insert_cols(self.sheet, self.cur.col, 1);
            }
            A::DeleteRow => {
                self.snapshot();
                self.wb.delete_rows(self.sheet, self.cur.row, 1);
            }
            A::DeleteCol => {
                self.snapshot();
                self.wb.delete_cols(self.sheet, self.cur.col, 1);
            }
            A::NewSheet => {
                self.snapshot();
                self.sheet = self.wb.add_sheet();
            }
            A::Chart => {
                self.chart = Some(Chart {
                    kind: ChartKind::Barres,
                    sheet: self.sheet,
                    range: self.selection(),
                });
            }
            A::Functions => self.functions_open = true,
            A::Number(nf) => self.update_format(|f| f.number = nf),
            A::Bold => {
                let on = !self.wb.format(self.sheet, self.cur).bold;
                self.update_format(|f| f.bold = on);
            }
            A::Italic => {
                let on = !self.wb.format(self.sheet, self.cur).italic;
                self.update_format(|f| f.italic = on);
            }
            A::Fill(i) => {
                if let Some(&(_, c)) = FILLS.get(i) {
                    self.update_format(|f| f.fill = c);
                }
            }
            A::CondFormat => self.open_cond_dialog(),
            A::SortAsc | A::SortDesc => {
                self.snapshot();
                self.wb
                    .sort_rows(self.sheet, self.selection(), self.cur.col, a == A::SortAsc);
            }
            A::AutoSum => self.autosum(),
            A::FlashFill => {
                self.commit();
                if self.suggest_flash(false) {
                    self.accept_flash();
                }
            }
            A::AutoFilter => self.toggle_auto_filter(),
            A::FormulaWizard => self.open_wizard(),
            A::AskQuestion => self.open_question(),
            A::Relire => {
                self.commit();
                self.relecture = Some(self.wb.relire());
            }
            A::Pourquoi => self.ouvrir_pourquoi(),
            A::QuiDepend => self.ouvrir_qui_depend(),
            A::GardeFou => self.ouvrir_garde(),
            A::GardesDevines => self.ouvrir_devines(),
            A::NouveauRepere => self.nouveau_repere(ctx),
            A::QuickAnalysis => self.open_quick_analysis(ctx, None),
            A::FormatAsTable => {
                self.snapshot();
                let r = self.wb.format_as_table(self.sheet, self.selection());
                self.anchor = r.start;
                self.cur = r.end;
            }
            A::ExplainFormulas => self.explain_formulas = !self.explain_formulas,
            A::RelectureDiscrete => self.discrete.active = !self.discrete.active,
            A::TotalSuitListe => self.total_suit = !self.total_suit,
            A::ColonnePresente => {
                self.colonne_presente = !self.colonne_presente;
                self.presente = None;
            }
            A::TableauComplete => {
                self.tableau_complete = !self.tableau_complete;
                self.complete = None;
                self.suite = None;
            }
            A::NewFromTemplate => self.templates_open = true,
            A::Pivot => self.open_pivot(ctx),
            A::RefreshPivots => self.refresh_pivots(ctx),
            A::RecentQuestions => self.open_question(),
            A::ImportBank => self.open_bank_dialog(ctx),
            A::BankRules => {
                self.rules_dialog = Some(self.wb.effective_bank_rules(crate::tr::lang()));
            }
            A::Gantt => {
                self.commit();
                let lang = crate::tr::lang();
                let sel = self.selection();
                let r = if sel.start == sel.end {
                    self.wb.current_region(self.sheet, self.cur)
                } else {
                    sel
                };
                self.snapshot();
                match self.wb.make_gantt(self.sheet, r, lang) {
                    Ok(s) => {
                        self.sheet = s;
                        self.cur = CellRef::new(0, 0);
                        self.anchor = self.cur;
                        self.show_sheet_chart();
                    }
                    Err(e) => {
                        self.undo_once();
                        self.redo.clear();
                        self.notify(ctx, e.message(lang), true);
                    }
                }
            }
            A::ExchangeRates => self.rates_dialog = Some(RatesDialog::new(&self.wb.rates)),
            A::WrapText => self.toggle_wrap(ctx),
            A::AutoFitRows => self.fit_selected_rows(ctx),
            A::GoalSeek => self.ouvrir_valeur_cible(),
            A::Solver => self.ouvrir_solveur(),
            A::ForecastSheet => self.ouvrir_prevision(),
            A::Anomalies => self.ouvrir_anomalies(),
        }
    }

    /// Une action venue du clavier ou de la barre native : la même touche peut arriver
    /// par les deux chemins, on ne l'exécute qu'une fois. Pendant une saisie, le texte
    /// garde ses propres raccourcis.
    pub fn perform_once(&mut self, ctx: &egui::Context, a: CalcAction) {
        let now = ctx.input(|i| i.time);
        if let Some((last, t)) = self.last_act
            && last == a
            && now - t < 0.4
        {
            return;
        }
        let typing = self.edit.is_some()
            || ctx
                .memory(|m| m.focused())
                .is_some_and(|f| Some(f) != self.grid_id);
        if typing && a.is_editing() {
            return;
        }
        self.last_act = Some((a, now));
        self.perform(ctx, a);
    }

    fn undo_once(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.wb, prev));
        }
    }

    fn redo_once(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.wb, next));
        }
    }

    /// La barre d'outils : sur plusieurs lignes au besoin, ou sur une seule ligne
    /// qui défile (fenêtre étroite, barre en bas).
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        if crate::tactile::etroit(ui.ctx()) {
            ui.horizontal(|ui| self.toolbar_contenu(ui));
        } else {
            ui.horizontal_wrapped(|ui| self.toolbar_contenu(ui));
        }
    }

    fn toolbar_contenu(&mut self, ui: &mut egui::Ui) {
        let fmt = self.wb.format(self.sheet, self.cur);
        {
            if ui
                .button("↶")
                .on_hover_text(tr("Annuler (Ctrl+Z)"))
                .clicked()
            {
                self.undo_once();
            }
            if ui
                .button("↷")
                .on_hover_text(tr("Rétablir (Ctrl+Y)"))
                .clicked()
            {
                self.redo_once();
            }
            ui.separator();
            if ui
                .selectable_label(fmt.bold, RichText::new(tr("G")).strong())
                .on_hover_text(tr("Gras (Ctrl+B)"))
                .clicked()
            {
                self.update_format(|f| f.bold = !fmt.bold);
            }
            if ui
                .selectable_label(fmt.italic, RichText::new(tr("I")).italics())
                .on_hover_text(tr("Italique (Ctrl+I)"))
                .clicked()
            {
                self.update_format(|f| f.italic = !fmt.italic);
            }
            ui.separator();
            for (label, tip, a) in [
                ("⬅", tr("Aligner à gauche"), HAlign::Left),
                ("↔", tr("Centrer"), HAlign::Center),
                ("➡", tr("Aligner à droite"), HAlign::Right),
            ] {
                if ui
                    .selectable_label(fmt.align == Some(a), label)
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.update_format(|f| f.align = Some(a));
                }
            }
            if ui
                .selectable_label(fmt.wrap, "↵")
                .on_hover_text(tr("Renvoyer à la ligne"))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.toggle_wrap(&ctx);
            }
            ui.separator();
            for (label, tip, nf) in [
                ("€", tr("Monétaire"), NumberFormat::Currency(2)),
                ("%", tr("Pourcentage"), NumberFormat::Percent(1)),
                (
                    "0,00",
                    tr("Nombre à deux décimales"),
                    NumberFormat::Number(2),
                ),
                ("📅", tr("Date"), NumberFormat::Date),
                ("123", tr("Standard"), NumberFormat::General),
            ] {
                if ui
                    .selectable_label(fmt.number == nf, label)
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.update_format(|f| f.number = nf);
                }
            }
            ui.separator();
            if ui
                .button("A→Z")
                .on_hover_text(tr("Trier la sélection par la colonne active"))
                .clicked()
            {
                self.snapshot();
                self.wb
                    .sort_rows(self.sheet, self.selection(), self.cur.col, true);
            }
            if ui
                .button("Z→A")
                .on_hover_text(tr("Trier par ordre décroissant"))
                .clicked()
            {
                self.snapshot();
                self.wb
                    .sort_rows(self.sheet, self.selection(), self.cur.col, false);
            }
            ui.separator();
            if ui
                .button(tr("Σ Somme"))
                .on_hover_text(tr("Insérer une somme sous la sélection"))
                .clicked()
            {
                self.autosum();
            }
            if ui
                .button("fx")
                .on_hover_text(tr("Liste des fonctions"))
                .clicked()
            {
                self.functions_open = !self.functions_open;
            }
            if ui
                .button(tr("📊 Graphique"))
                .on_hover_text(tr("Graphique de la sélection"))
                .clicked()
            {
                self.chart = Some(Chart {
                    kind: ChartKind::Barres,
                    sheet: self.sheet,
                    range: self.selection(),
                });
            }
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.wb.title)
                    .hint_text(tr("Titre du classeur"))
                    .desired_width(180.0),
            );
        }
    }

    /// Σ : une somme, comme le bouton de Calc.
    /// - une plage verticale : la somme se place dessous ;
    /// - une plage horizontale : à sa droite ;
    /// - une seule cellule : elle reçoit la somme des nombres juste au-dessus.
    fn autosum(&mut self) {
        let r = self.selection();
        let (target, from, to) = if r.start == r.end {
            let col = r.start.col;
            let mut top = r.start.row;
            while top > 0
                && matches!(
                    self.wb.value(self.sheet, CellRef::new(top - 1, col)),
                    Value::Number(_)
                )
            {
                top -= 1;
            }
            if top == r.start.row {
                return;
            }
            (
                r.start,
                CellRef::new(top, col),
                CellRef::new(r.start.row - 1, col),
            )
        } else if r.start.row == r.end.row {
            (CellRef::new(r.start.row, r.end.col + 1), r.start, r.end)
        } else {
            (
                CellRef::new(r.end.row + 1, r.start.col),
                r.start,
                CellRef::new(r.end.row, r.start.col),
            )
        };
        self.snapshot();
        let f = format!("=SOMME({}:{})", from.name(), to.name());
        self.wb.set_input(self.sheet, target, &f);
        self.cur = target;
        self.anchor = target;
    }

    fn formula_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let name = if self.anchor == self.cur {
                self.cur.name()
            } else {
                self.selection().name()
            };
            ui.add_sized(
                [86.0, 22.0],
                egui::Label::new(RichText::new(name).monospace().strong()),
            );
            if ui
                .add(egui::Button::new(RichText::new("ƒx").italics().strong()).frame(false))
                .on_hover_text(tr("Assistant de formule (Maj+F3)"))
                .clicked()
            {
                self.open_wizard();
            }
            let mut text = match &self.edit {
                Some(t) => t.clone(),
                None => self.wb.input(self.sheet, self.cur).to_string(),
            };
            let r = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id(egui::Id::unique("calc-formula-bar"))
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
            if r.gained_focus() && self.edit.is_none() {
                self.edit = Some(text.clone());
            }
            if r.changed() {
                self.edit = Some(text);
            }
            if r.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.edit = None;
                } else if self.edit.is_some() && !self.focus_edit {
                    self.commit();
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.move_by(1, 0, false);
                    }
                }
            }
        });
    }

    fn sheet_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut remove = None;
            for i in 0..self.wb.sheets.len() {
                if let Some((k, name)) = &mut self.rename
                    && *k == i
                {
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(110.0));
                    r.request_focus();
                    if r.lost_focus() {
                        let (k, n) = (*k, name.clone());
                        self.snapshot();
                        self.wb.rename_sheet(k, &n);
                        self.rename = None;
                    }
                    continue;
                }
                let name = self.wb.sheets[i].name.clone();
                let r = ui.selectable_label(self.sheet == i, name.as_str());
                if r.clicked() {
                    self.commit();
                    self.sheet = i;
                    self.show_sheet_chart();
                }
                if r.double_clicked() {
                    self.rename = Some((i, name.clone()));
                }
                r.context_menu(|ui| {
                    if ui.button(tr("Renommer")).clicked() {
                        self.rename = Some((i, name.clone()));
                    }
                    if ui
                        .add_enabled(
                            self.wb.sheets.len() > 1,
                            egui::Button::new(tr("Supprimer la feuille")),
                        )
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
            if ui
                .button("+")
                .on_hover_text(tr("Nouvelle feuille"))
                .clicked()
            {
                self.snapshot();
                self.sheet = self.wb.add_sheet();
            }
            if let Some(i) = remove {
                self.snapshot();
                self.wb.remove_sheet(i);
                self.sheet = self.sheet.min(self.wb.sheets.len().saturating_sub(1));
            }
        });
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let (sum, n, filled, min, max) = self.stats();
        let f = |x: f64| varium_core::filters::format_number((x * 1e9).round() / 1e9, None);
        ui.horizontal(|ui| {
            ui.label(trf!(
                "Feuille {v} sur {sheet_count}",
                v = self.sheet + 1,
                sheet_count = self.sheet_count()
            ));
            ui.separator();
            if n > 0 {
                ui.label(trf!("Somme : {v}", v = f(sum)));
                ui.label(trf!("Moyenne : {v}", v = f(sum / n as f64)));
                ui.label(trf!("Min : {v}", v = f(min)));
                ui.label(trf!("Max : {v}", v = f(max)));
                ui.separator();
            }
            ui.label(trf!("Nombre : {filled}", filled));
            self.pastille_relecture(ui);
            self.pastille_gardes(ui);
            self.pastille_devines(ui);
            self.apercu_saisie(ui);
            // Cellule en erreur : l'explication en mots simples.
            if let Some(cause) = self.wb.error_cause(self.sheet, self.cur) {
                ui.separator();
                ui.colored_label(Color32::from_rgb(0xD0, 0x30, 0x2A), error_text(&cause));
            } else if self.flash.is_some() {
                ui.separator();
                ui.label(
                    RichText::new(tr("Remplissage instantané proposé : Entrée pour accepter"))
                        .weak(),
                );
            }
        });
    }

    /// Volets figés de la feuille active (bornés pour l'affichage).
    fn frozen(&self) -> (u32, u32) {
        self.wb
            .sheets
            .get(self.sheet)
            .map_or((0, 0), |s| (s.frozen_rows.min(200), s.frozen_cols.min(50)))
    }

    fn set_frozen(&mut self, rows: u32, cols: u32) {
        self.snapshot();
        self.wb.set_frozen(self.sheet, rows, cols);
    }

    /// Dessine une cellule (fond, mise en forme conditionnelle, texte).
    fn paint_cell(
        &self,
        ui: &egui::Ui,
        p: &egui::Painter,
        cr: Rect,
        at: CellRef,
        g: &GridPaint,
        wb: &Workbook,
    ) {
        let fmt = wb.format(self.sheet, at);
        let value = wb.value(self.sheet, at);
        let cond = if g.cond.is_empty() {
            None
        } else {
            g.cond.paint(at, &value)
        };
        let fill = cond.and_then(|c| c.fill).or(fmt.fill);
        if let Some([rr, gg, bb]) = fill {
            p.rect_filled(cr, 0.0, Color32::from_rgb(rr, gg, bb));
        }
        if let Some((frac, [rr, gg, bb])) = cond.and_then(|c| c.bar) {
            let w = (cr.width() - 4.0) * frac.clamp(0.0, 1.0);
            let bar = Rect::from_min_size(
                cr.min + Vec2::new(2.0, 3.0),
                Vec2::new(w, cr.height() - 6.0),
            );
            p.rect_filled(bar, 2.0, Color32::from_rgb(rr, gg, bb).gamma_multiply(0.75));
        }
        if sel_contains(g.sel, at) && g.sel.start != g.sel.end {
            p.rect_filled(cr, 0.0, g.accent.gamma_multiply(0.16));
        }
        p.line_segment(
            [cr.right_top(), cr.right_bottom()],
            Stroke::new(1.0, g.line),
        );
        p.line_segment(
            [cr.left_bottom(), cr.right_bottom()],
            Stroke::new(1.0, g.line),
        );
        if self.edit.is_some() && at == self.cur {
            return;
        }
        // Remplissage instantané proposé : en gris et en italique.
        if let Some(text) = self
            .flash
            .as_ref()
            .filter(|f| f.sheet == self.sheet)
            .and_then(|f| f.cells.get(&at))
        {
            let galley = ui.painter().layout_no_wrap(
                text.clone(),
                FontId::proportional(14.0 * g.k),
                g.ink.gamma_multiply(0.45),
            );
            let pos = Pos2::new(cr.left() + 4.0, cr.center().y - galley.size().y / 2.0);
            p.with_clip_rect(cr.intersect(p.clip_rect()))
                .galley(pos, galley, g.ink);
            return;
        }
        if matches!(value, Value::Empty) {
            return;
        }
        let text = wb.display(self.sheet, at);
        let align = fmt.align.unwrap_or(match value {
            Value::Number(_) => HAlign::Right,
            Value::Bool(_) | Value::Error(_) => HAlign::Center,
            _ => HAlign::Left,
        });
        // Sur un fond coloré, le texte reste lisible quel que soit le thème.
        let base_ink = match fill {
            Some([rr, gg, bb]) if (rr as u32 + gg as u32 + bb as u32) > 450 => {
                Color32::from_gray(25)
            }
            Some(_) => Color32::from_gray(240),
            None => g.ink,
        };
        let color = match (&value, cond.and_then(|c| c.color).or(fmt.color)) {
            (Value::Error(_), None) => Color32::from_rgb(0xD0, 0x30, 0x2A),
            (_, Some([rr, gg, bb])) => Color32::from_rgb(rr, gg, bb),
            (Value::Number(x), None) if *x < 0.0 => Color32::from_rgb(0xC0, 0x28, 0x20),
            _ => base_ink,
        };
        let bold = fmt.bold || cond.is_some_and(|c| c.bold);
        let italic = fmt.italic || cond.is_some_and(|c| c.italic);
        let family = crate::fonts::family(varium_core::DocFont::Sans, bold, false);
        let mut job = egui::text::LayoutJob::single_section(
            text,
            egui::TextFormat {
                font_id: FontId::new(14.0 * g.k, family),
                color,
                italics: italic,
                ..Default::default()
            },
        );
        job.wrap.max_width = if fmt.wrap {
            (cr.width() - 8.0).max(10.0)
        } else {
            f32::INFINITY
        };
        let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
        // Texte sur plusieurs lignes plus haut que la cellule : depuis le haut.
        let y = if galley.size().y > cr.height() - 4.0 {
            cr.top() + 2.0
        } else {
            cr.center().y - galley.size().y / 2.0
        };
        let x = match align {
            HAlign::Left => cr.left() + 4.0,
            HAlign::Center => cr.center().x - galley.size().x / 2.0,
            HAlign::Right => cr.right() - 4.0 - galley.size().x,
        };
        // Le texte déborde à droite si les cellules voisines sont vides, comme dans Calc.
        let mut clip = cr;
        if matches!(value, Value::Text(_)) && align == HAlign::Left && !fmt.wrap {
            let mut c2 = at.col + 1;
            while c2 < g.cols.min(at.col + 6)
                && matches!(wb.value(self.sheet, CellRef::new(at.row, c2)), Value::Empty)
            {
                clip.max.x += g.widths.get(c2 as usize).copied().unwrap_or(0.0);
                c2 += 1;
            }
        }
        p.with_clip_rect(clip.intersect(p.clip_rect()))
            .galley(Pos2::new(x, y), galley, g.ink);
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        // Pincer (tablette) ou Ctrl + molette : zoom de la grille autour des doigts.
        let zone = ui.max_rect();
        let mut defile = egui::ScrollArea::both()
            .id_salt("calc-grid")
            .auto_shrink(false);
        if let Some((dz, _, centre)) = crate::tactile::pincement(ui, zone) {
            let avant = self.zoom;
            self.zoom = (avant * dz).clamp(0.5, 3.0);
            if self.zoom != avant {
                let off = crate::tactile::decalage_zoom(
                    self.grid_offset,
                    centre - zone.min,
                    avant,
                    self.zoom,
                );
                defile = defile.scroll_offset(off.max(Vec2::ZERO));
            }
        }
        let k = self.zoom;
        let row_hd = ROW_H * k;
        // Lignes que montre la grille (en-tête de colonnes déduit).
        self.lignes_visibles = ((zone.height() / row_hd).floor() as u32).saturating_sub(1);
        let head_w = HEAD_W * k;
        let tactile = crate::tactile::actif();
        // Bords des colonnes et des lignes : plus faciles à attraper au doigt.
        let tol = if tactile { 12.0 } else { 4.0 };
        let (used_r, used_c) = self.wb.used_size(self.sheet);
        let (fr, fc) = self.frozen();
        let rows = (used_r.max(self.cur.row + 1).max(fr) + 60).max(100);
        let cols = (used_c.max(self.cur.col + 1).max(fc) + 8).max(26);
        let fc = fc.min(cols);
        let mut xs = Vec::with_capacity(cols as usize + 1);
        let mut x = head_w;
        for c in 0..cols {
            xs.push(x);
            x += self.col_width(c) * k;
        }
        xs.push(x);
        let widths: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
        // Lignes masquées par le filtre automatique : hauteur nulle.
        let hidden = self.wb.filtered_rows(self.sheet);
        // Hauteurs des lignes (variables) ; lignes masquées par le filtre
        // automatique : hauteur nulle.
        let heights: Vec<f32> = (0..rows)
            .map(|r| {
                if hidden.contains(&r) {
                    0.0
                } else {
                    self.row_height(r) * k
                }
            })
            .collect();
        let mut ys = Vec::with_capacity(rows as usize + 1);
        let mut y = 0.0;
        for h in &heights {
            ys.push(y);
            y += h;
        }
        ys.push(y);
        let row_h = |r: u32| heights.get(r as usize).copied().unwrap_or(row_hd);
        let total = Vec2::new(x, row_hd + ys[rows as usize]);
        let dark = ui.visuals().dark_mode;
        let (bg, line, head_bg, ink) = if dark {
            (
                Color32::from_gray(28),
                Color32::from_gray(58),
                Color32::from_gray(40),
                Color32::from_gray(225),
            )
        } else {
            (
                Color32::WHITE,
                Color32::from_gray(218),
                Color32::from_gray(242),
                Color32::from_gray(25),
            )
        };
        let accent = if dark {
            Color32::from_rgb(0x8A, 0xB4, 0xF8)
        } else {
            Color32::from_rgb(0x1F, 0x5F, 0xBF)
        };
        let cond = match &self.qa_preview {
            Some((_, w)) => w.cond_formatter(self.sheet),
            None => self.wb.cond_formatter(self.sheet),
        };
        let gp = GridPaint {
            cond,
            sel: self.selection(),
            accent,
            line,
            ink,
            cols,
            widths: widths.clone(),
            k,
        };

        let sortie = defile.show_viewport(ui, |ui, viewport| {
            let (rect, resp) = ui.allocate_exact_size(total, Sense::click_and_drag());
            self.grid_id = Some(resp.id);
            // Aperçu de l'analyse rapide : la feuille telle qu'elle serait.
            let view: &Workbook = match &self.qa_preview {
                Some((_, w)) => w,
                None => &self.wb,
            };
            let origin = rect.min;
            let clip = ui.clip_rect();
            let painter = ui.painter_at(clip);
            painter.rect_filled(clip, 0.0, bg);
            let top = clip.top();
            let left = clip.left();
            // Hauteur de l'en-tête et des lignes figées ; largeur de l'en-tête
            // et des colonnes figées.
            let band_y = row_hd + ys[fr.min(rows) as usize];
            let band_x = xs[fc as usize];
            let row_at =
                |local: f32| -> u32 { (ys.partition_point(|&v| v <= local).max(1) - 1) as u32 };
            let first_row = row_at(viewport.min.y - row_hd).saturating_sub(1);
            let last_row = (row_at(viewport.max.y) + 2).min(rows);
            let first_col = xs
                .iter()
                .position(|&cx| cx + 400.0 > viewport.min.x)
                .unwrap_or(0) as u32;
            let last_col = (xs
                .iter()
                .position(|&cx| cx > viewport.max.x)
                .unwrap_or(xs.len() - 1) as u32)
                .min(cols);
            let sel = gp.sel;

            // Position à l'écran : les lignes et colonnes figées restent collées
            // aux bords, les autres défilent.
            let row_y = |r: u32| {
                (if r < fr { top } else { origin.y }) + row_hd + ys[(r as usize).min(ys.len() - 1)]
            };
            let col_x = |c: u32| (if c < fc { left } else { origin.x }) + xs[c as usize];
            let cell_rect = |r: u32, c: u32| {
                Rect::from_min_size(
                    Pos2::new(col_x(c), row_y(r)),
                    Vec2::new(widths[c as usize], row_h(r)),
                )
            };
            // Zones : cœur défilant, bandeau des lignes figées, des colonnes
            // figées, et coin figé.
            let body = Rect::from_min_max(Pos2::new(left + band_x, top + band_y), clip.max);
            let rows_band = Rect::from_min_max(
                Pos2::new(left + band_x, top + row_hd),
                Pos2::new(clip.right(), top + band_y),
            );
            let cols_band = Rect::from_min_max(
                Pos2::new(left + head_w, top + band_y),
                Pos2::new(left + band_x, clip.bottom()),
            );
            let corner = Rect::from_min_max(
                Pos2::new(left + head_w, top + row_hd),
                Pos2::new(left + band_x, top + band_y),
            );
            let area_of = |at: CellRef| match (at.row < fr, at.col < fc) {
                (false, false) => body,
                (true, false) => rows_band,
                (false, true) => cols_band,
                (true, true) => corner,
            };
            let body_rows = first_row.max(fr)..last_row;
            let body_cols = first_col.max(fc)..last_col;
            let regions = [
                (body_rows.clone(), body_cols.clone(), body),
                (0..fr.min(rows), body_cols, rows_band),
                (body_rows, 0..fc, cols_band),
                (0..fr.min(rows), 0..fc, corner),
            ];

            // Cellules
            for (rr, cc, area) in regions {
                let area = area.intersect(clip);
                if area.width() <= 0.0 || area.height() <= 0.0 {
                    continue;
                }
                let p = painter.with_clip_rect(area);
                for r in rr.clone() {
                    if hidden.contains(&r) {
                        continue;
                    }
                    for c in cc.clone() {
                        self.paint_cell(ui, &p, cell_rect(r, c), CellRef::new(r, c), &gp, view);
                    }
                }
            }
            // « Le classeur se relit tout seul » : soulignement ondulé, comme un
            // correcteur d'orthographe (pas sur un aperçu d'analyse rapide).
            if self.discrete.active && self.qa_preview.is_none() {
                for (&(feuille, at), &grave) in &self.discrete.cellules {
                    if feuille != self.sheet
                        || at.row >= rows
                        || at.col >= cols
                        || hidden.contains(&at.row)
                    {
                        continue;
                    }
                    let cr = cell_rect(at.row, at.col);
                    let zone = area_of(at).intersect(clip);
                    if !zone.intersects(cr) {
                        continue;
                    }
                    let couleur = if grave {
                        Color32::from_rgb(0xE0, 0x8A, 0x10)
                    } else {
                        Color32::from_rgb(0x4A, 0x8A, 0xD8)
                    };
                    vague(&painter.with_clip_rect(zone), cr, couleur, gp.k);
                }
            }
            // « Garde-fou des totaux » : un coin bleu sur les cellules gardées, rouge
            // quand le garde-fou est franchi.
            if self.qa_preview.is_none() && !self.wb.sheets[self.sheet].gardes.is_empty() {
                let feuille = self.sheet;
                let franchis: Vec<CellRef> = self
                    .gardes_franchis()
                    .iter()
                    .filter(|a| a.feuille == feuille)
                    .map(|a| a.garde.cellule)
                    .collect();
                for g in &self.wb.sheets[self.sheet].gardes {
                    let at = g.cellule;
                    if at.row >= rows || at.col >= cols || hidden.contains(&at.row) {
                        continue;
                    }
                    let cr = cell_rect(at.row, at.col);
                    let zone = area_of(at).intersect(clip);
                    if !zone.intersects(cr) {
                        continue;
                    }
                    let couleur = if franchis.contains(&at) {
                        garde::ROUGE_GARDE
                    } else {
                        garde::BLEU_GARDE
                    };
                    let t = (7.0 * gp.k).clamp(4.0, 12.0);
                    painter
                        .with_clip_rect(zone)
                        .add(egui::Shape::convex_polygon(
                            vec![
                                cr.left_top(),
                                cr.left_top() + Vec2::new(t, 0.0),
                                cr.left_top() + Vec2::new(0.0, t),
                            ],
                            couleur,
                            Stroke::NONE,
                        ));
                }
            }
            // « Pourquoi cette valeur a changé ? » : les causes encadrées en orange,
            // les étapes en pointillés bleus, la cellule étudiée en vert.
            if let Some((e, _)) = &self.pourquoi
                && self.qa_preview.is_none()
            {
                let etudiee = (e.feuille, e.cellule, None);
                for (feuille, at, cause) in e
                    .cellules()
                    .map(|(f, c, cause)| (f, c, Some(cause)))
                    .chain(std::iter::once(etudiee))
                {
                    if feuille != self.sheet
                        || at.row >= rows
                        || at.col >= cols
                        || hidden.contains(&at.row)
                    {
                        continue;
                    }
                    let cr = cell_rect(at.row, at.col);
                    let zone = area_of(at).intersect(clip);
                    if !zone.intersects(cr) {
                        continue;
                    }
                    let p = painter.with_clip_rect(zone);
                    let r = cr.shrink(1.5);
                    match cause {
                        Some(true) => {
                            let orange = Color32::from_rgb(0xE0, 0x8A, 0x10);
                            p.rect_filled(r, 0.0, orange.gamma_multiply(0.18));
                            p.rect_stroke(
                                r,
                                0.0,
                                Stroke::new(2.0, orange),
                                egui::StrokeKind::Inside,
                            );
                        }
                        Some(false) => {
                            let bleu = Color32::from_rgb(0x4A, 0x8A, 0xD8);
                            p.extend(egui::Shape::dashed_line(
                                &[
                                    r.left_top(),
                                    r.right_top(),
                                    r.right_bottom(),
                                    r.left_bottom(),
                                    r.left_top(),
                                ],
                                Stroke::new(1.5, bleu),
                                4.0,
                                3.0,
                            ));
                        }
                        None => {
                            let vert = Color32::from_rgb(40, 150, 70);
                            p.rect_stroke(r, 0.0, Stroke::new(2.5, vert), egui::StrokeKind::Inside);
                        }
                    }
                }
            }
            // « Qui dépend de moi ? » : la cellule étudiée en violet, les totaux en
            // vert, les étapes en pointillés bleus.
            if let Some(q) = &self.qui_depend
                && self.qa_preview.is_none()
            {
                let i = &q.impact;
                for (feuille, at, total) in i
                    .dependants
                    .iter()
                    .map(|d| (d.feuille, d.cellule, Some(d.total)))
                    .chain(std::iter::once((i.feuille, i.cellule, None)))
                {
                    if feuille != self.sheet
                        || at.row >= rows
                        || at.col >= cols
                        || hidden.contains(&at.row)
                    {
                        continue;
                    }
                    let cr = cell_rect(at.row, at.col);
                    let zone = area_of(at).intersect(clip);
                    if !zone.intersects(cr) {
                        continue;
                    }
                    let p = painter.with_clip_rect(zone);
                    let r = cr.shrink(1.5);
                    match total {
                        Some(true) => {
                            let vert = Color32::from_rgb(40, 150, 70);
                            p.rect_filled(r, 0.0, vert.gamma_multiply(0.12));
                            p.rect_stroke(r, 0.0, Stroke::new(2.0, vert), egui::StrokeKind::Inside);
                        }
                        Some(false) => {
                            let bleu = Color32::from_rgb(0x4A, 0x8A, 0xD8);
                            p.extend(egui::Shape::dashed_line(
                                &[
                                    r.left_top(),
                                    r.right_top(),
                                    r.right_bottom(),
                                    r.left_bottom(),
                                    r.left_top(),
                                ],
                                Stroke::new(1.5, bleu),
                                4.0,
                                3.0,
                            ));
                        }
                        None => {
                            let violet = Color32::from_rgb(0x8A, 0x5C, 0xD0);
                            p.rect_stroke(
                                r,
                                0.0,
                                Stroke::new(2.5, violet),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                }
            }
            // Séparation des volets figés
            let freeze = Stroke::new(1.5, line.gamma_multiply(2.0));
            if fr > 0 {
                painter.line_segment(
                    [
                        Pos2::new(left, top + band_y),
                        Pos2::new(clip.right(), top + band_y),
                    ],
                    freeze,
                );
            }
            if fc > 0 {
                painter.line_segment(
                    [
                        Pos2::new(left + band_x, top),
                        Pos2::new(left + band_x, clip.bottom()),
                    ],
                    freeze,
                );
            }

            // Cellule active et sélection
            let ar = cell_rect(self.cur.row, self.cur.col);
            painter
                .with_clip_rect(area_of(self.cur).intersect(clip))
                .rect_stroke(ar, 0.0, Stroke::new(2.0, accent), egui::StrokeKind::Inside);
            if sel.start != sel.end {
                let sr = cell_rect(sel.start.row, sel.start.col)
                    .union(cell_rect(sel.end.row, sel.end.col));
                let cells_area =
                    Rect::from_min_max(Pos2::new(left + head_w, top + row_hd), clip.max);
                painter.with_clip_rect(cells_area).rect_stroke(
                    sr,
                    0.0,
                    Stroke::new(1.5, accent),
                    egui::StrokeKind::Inside,
                );
            }

            // Boutons du filtre automatique, dans la ligne d'en-tête du tableau.
            let mut filter_buttons: Vec<(Rect, u32)> = Vec::new();
            if let Some(af) = self
                .wb
                .sheets
                .get(self.sheet)
                .and_then(|s| s.auto_filter.as_ref())
            {
                let hr = af.range.start.row;
                if hr < rows && !hidden.contains(&hr) {
                    for c in af.range.start.col..=af.range.end.col.min(cols.saturating_sub(1)) {
                        let cr = cell_rect(hr, c);
                        let b = Rect::from_min_size(
                            Pos2::new(cr.right() - 18.0, cr.top() + 4.0),
                            Vec2::new(15.0, (cr.height() - 8.0).max(8.0)),
                        );
                        let zone = area_of(CellRef::new(hr, c)).intersect(clip);
                        if !zone.intersects(b) {
                            continue;
                        }
                        let p = painter.with_clip_rect(zone);
                        let active = af.is_active(c);
                        p.rect_filled(b, 3.0, if active { accent } else { head_bg });
                        p.rect_stroke(
                            b,
                            3.0,
                            Stroke::new(1.0, line.gamma_multiply(1.8)),
                            egui::StrokeKind::Inside,
                        );
                        let m = b.center();
                        let tri = if active { Color32::WHITE } else { ink };
                        p.add(egui::Shape::convex_polygon(
                            vec![
                                m + Vec2::new(-4.0, -2.0),
                                m + Vec2::new(4.0, -2.0),
                                m + Vec2::new(0.0, 3.0),
                            ],
                            tri,
                            Stroke::NONE,
                        ));
                        filter_buttons.push((b, c));
                    }
                }
            }

            // Bouton de l'analyse rapide, au coin de la sélection.
            if sel.start != sel.end
                && self.edit.is_none()
                && self.qa.is_none()
                && !resp.dragged()
                && self.dragging_col.is_none()
            {
                let sr = cell_rect(sel.start.row, sel.start.col)
                    .union(cell_rect(sel.end.row, sel.end.col));
                // En mode tablette, la poignée de sélection prend le coin.
                let br = if tactile {
                    Rect::from_min_size(sr.right_top() + Vec2::new(6.0, 0.0), Vec2::splat(34.0))
                } else {
                    Rect::from_min_size(sr.right_bottom() + Vec2::new(2.0, 2.0), Vec2::splat(22.0))
                };
                if body.intersect(clip).contains_rect(br) {
                    let b = ui
                        .put(br, egui::Button::new("⚡").small())
                        .on_hover_text(tr(
                            "Analyse rapide (Ctrl+Q) : totaux, graphiques, mises en forme",
                        ));
                    if b.clicked() {
                        let ctx = ui.ctx().clone();
                        self.open_quick_analysis(&ctx, Some(br.right_bottom()));
                    }
                }
            }

            // En-têtes (dessinés par-dessus, collés aux bords visibles)
            let head_font = FontId::proportional(12.5 * k);
            let col_heads = Rect::from_min_max(
                Pos2::new(left + band_x, top),
                Pos2::new(clip.right(), top + row_hd),
            );
            let row_heads = Rect::from_min_max(
                Pos2::new(left, top + band_y),
                Pos2::new(left + head_w, clip.bottom()),
            );
            for c in (0..fc).chain(first_col.max(fc)..last_col) {
                let p = if c < fc {
                    painter.clone()
                } else {
                    painter.with_clip_rect(col_heads.intersect(clip))
                };
                let cr = cell_rect(0, c);
                let hr = Rect::from_min_max(
                    Pos2::new(cr.left(), top),
                    Pos2::new(cr.right(), top + row_hd),
                );
                let on = c >= sel.start.col && c <= sel.end.col;
                p.rect_filled(
                    hr,
                    0.0,
                    if on {
                        accent.gamma_multiply(0.25)
                    } else {
                        head_bg
                    },
                );
                p.line_segment([hr.right_top(), hr.right_bottom()], Stroke::new(1.0, line));
                p.text(
                    hr.center(),
                    Align2::CENTER_CENTER,
                    varium_calc::col_name(c),
                    head_font.clone(),
                    ink,
                );
            }
            for r in (0..fr.min(rows)).chain(first_row.max(fr)..last_row) {
                if hidden.contains(&r) {
                    continue;
                }
                let p = if r < fr {
                    painter.clone()
                } else {
                    painter.with_clip_rect(row_heads.intersect(clip))
                };
                let y = row_y(r);
                let hr =
                    Rect::from_min_max(Pos2::new(left, y), Pos2::new(left + head_w, y + row_h(r)));
                let on = r >= sel.start.row && r <= sel.end.row;
                p.rect_filled(
                    hr,
                    0.0,
                    if on {
                        accent.gamma_multiply(0.25)
                    } else {
                        head_bg
                    },
                );
                p.line_segment(
                    [hr.left_bottom(), hr.right_bottom()],
                    Stroke::new(1.0, line),
                );
                // Numéros en bleu sous des lignes masquées, comme dans Calc.
                let after_hidden = r > 0 && hidden.contains(&(r - 1));
                p.text(
                    hr.center(),
                    Align2::CENTER_CENTER,
                    (r + 1).to_string(),
                    head_font.clone(),
                    if after_hidden || hidden.contains(&(r + 1)) {
                        accent
                    } else {
                        ink
                    },
                );
            }
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(left, top), Vec2::new(head_w, row_hd)),
                0.0,
                head_bg,
            );

            // Souris : sélection, édition, largeur des colonnes. Dans les
            // volets figés, la position ne dépend pas du défilement.
            let to_col = |x: f32| -> Option<u32> {
                let local = if x < left + band_x {
                    x - left
                } else {
                    x - origin.x
                };
                xs.windows(2)
                    .position(|w| local >= w[0] && local < w[1])
                    .map(|c| c as u32)
            };
            let to_row = |y: f32| -> i64 {
                let local = if y < top + band_y {
                    y - top
                } else {
                    y - origin.y
                } - row_hd;
                if local < 0.0 {
                    -1
                } else {
                    i64::from(row_at(local))
                }
            };
            let to_cell = |p: Pos2| -> Option<CellRef> {
                if p.y < top + row_hd || p.x < left + head_w {
                    return None;
                }
                let r = to_row(p.y);
                let c = to_col(p.x)?;
                (r >= 0).then(|| CellRef::new(r as u32, c))
            };
            // Mode tablette : bords des en-têtes gardés pour le redimensionnement,
            // et poignée ronde au coin de la sélection pour l'étendre au doigt.
            if tactile {
                let ctx = ui.ctx().clone();
                for c in (0..fc).chain(first_col.max(fc)..last_col) {
                    let bx = col_x(c) + widths[c as usize];
                    crate::tactile::zone_exclue(
                        &ctx,
                        Rect::from_center_size(
                            Pos2::new(bx, top + row_hd / 2.0),
                            Vec2::new(2.0 * tol, row_hd),
                        ),
                    );
                }
                for r in (0..fr.min(rows)).chain(first_row.max(fr)..last_row) {
                    let by = row_y(r) + row_h(r);
                    crate::tactile::zone_exclue(
                        &ctx,
                        Rect::from_center_size(
                            Pos2::new(left + head_w / 2.0, by),
                            Vec2::new(head_w, 2.0 * tol),
                        ),
                    );
                }
                let sr = cell_rect(sel.start.row, sel.start.col)
                    .union(cell_rect(sel.end.row, sel.end.col));
                let coin = sr.right_bottom();
                let cellules = Rect::from_min_max(Pos2::new(left + head_w, top + row_hd), clip.max);
                if self.edit.is_none() && cellules.expand(2.0).contains(coin) {
                    let prise = Rect::from_center_size(coin, Vec2::splat(crate::tactile::CIBLE));
                    crate::tactile::zone_exclue(&ctx, prise);
                    let h = ui.interact(prise, resp.id.with("poignee"), Sense::drag());
                    painter.circle(coin, 7.5, Color32::WHITE, Stroke::new(2.5, accent));
                    if h.drag_started() {
                        self.commit();
                        self.anchor = sel.start;
                        self.cur = sel.end;
                    }
                    if h.dragged()
                        && let Some(cell) = h.interact_pointer_pos().and_then(to_cell)
                    {
                        self.cur = cell;
                    }
                }
            }
            // Ligne dont le bord bas est sous le pointeur (en-tête des lignes).
            let row_border = |y: f32| -> Option<u32> {
                let r = to_row(y);
                if r < 0 {
                    return None;
                }
                let r = r as u32;
                let bottom = row_y(r) + row_h(r);
                if (bottom - y).abs() <= tol {
                    Some(r)
                } else if r > 0 && (row_y(r) - y).abs() <= tol && row_h(r - 1) > 0.0 {
                    Some(r - 1)
                } else {
                    None
                }
            };
            // « Le classeur se relit tout seul » : ce qui est signalé sous le pointeur.
            let survolee = if self.edit.is_none() && !resp.dragged() {
                resp.hover_pos()
                    .filter(|hp| filter_buttons.iter().all(|(b, _)| !b.contains(*hp)))
                    .and_then(&to_cell)
            } else {
                None
            };
            let notes: Vec<(bool, String)> = survolee
                .map(|cell| self.notes_relecture(cell))
                .unwrap_or_default();
            // « Garde-fou des totaux » : la règle de la cellule survolée.
            let note_garde = survolee.and_then(|cell| self.note_garde(cell));
            // `sans_erreurs` : l'erreur de calcul est déjà expliquée au-dessus.
            let afficher_notes = |ui: &mut egui::Ui, sans_erreurs: bool| {
                if let Some((franchi, n)) = &note_garde {
                    let couleur = if *franchi {
                        garde::ROUGE_GARDE
                    } else {
                        garde::BLEU_GARDE
                    };
                    ui.colored_label(couleur, n);
                }
                for (erreur, n) in &notes {
                    if !(sans_erreurs && *erreur) {
                        ui.colored_label(Color32::from_rgb(0xC0, 0x78, 0x10), n);
                    }
                }
                if !notes.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            "Cliquez sur la pastille de la barre d'état pour corriger.",
                        ))
                        .weak(),
                    );
                }
            };
            // Formules en clair : explication au survol.
            if self.explain_formulas
                && self.edit.is_none()
                && !resp.dragged()
                && let Some(hp) = resp.hover_pos()
                && filter_buttons.iter().all(|(b, _)| !b.contains(hp))
                && let Some(cell) = to_cell(hp)
                && self.wb.input(self.sheet, cell).starts_with('=')
            {
                let input = self.wb.input(self.sheet, cell).to_string();
                let tree = self.wb.formula_tree(self.sheet, &input);
                let err = self.wb.error_cause(self.sheet, cell);
                resp.clone().on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(380.0);
                    ui.label(RichText::new(&input).monospace());
                    if let Some(t) = &tree {
                        ui.label(explain_formula(t));
                    }
                    if let Some(e) = &err {
                        ui.colored_label(Color32::from_rgb(0xD0, 0x30, 0x2A), error_text(e));
                    }
                    afficher_notes(ui, err.is_some());
                });
            } else if !notes.is_empty() || note_garde.is_some() {
                resp.clone().on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(380.0);
                    afficher_notes(ui, false);
                });
            }
            // Clic sur un bouton de filtre : son menu, sans changer la sélection.
            let on_filter_button = resp
                .interact_pointer_pos()
                .and_then(|p| filter_buttons.iter().find(|(b, _)| b.contains(p)).copied());
            if let Some((b, c)) = on_filter_button {
                if resp.clicked() {
                    let ctx = ui.ctx().clone();
                    if self.filter_popup.as_ref().is_some_and(|f| f.col == c) {
                        self.filter_popup = None;
                    } else {
                        self.open_filter_popup(&ctx, c, b.left_bottom() + Vec2::new(0.0, 2.0));
                    }
                }
            } else if let Some(p) = resp.interact_pointer_pos() {
                // Redimensionner une colonne : glisser son bord dans l'en-tête.
                if resp.drag_started() && p.y < top + row_hd {
                    let border = (1..xs.len()).find(|&k| {
                        let bx = if k <= fc as usize { left } else { origin.x } + xs[k];
                        (bx - p.x).abs() < tol && (k <= fc as usize || bx >= left + band_x)
                    });
                    if let Some(k) = border {
                        self.dragging_col = Some(((k - 1) as u32, p.x));
                    }
                }
                // Hauteur d'une ligne : glisser son bord bas dans l'en-tête.
                if resp.drag_started()
                    && self.dragging_col.is_none()
                    && p.x < left + head_w
                    && p.y >= top + row_hd
                    && let Some(r) = row_border(p.y)
                {
                    self.snapshot();
                    self.dragging_row = Some(r);
                }
                if let Some((c, _)) = self.dragging_col {
                    let w = ((p.x - col_x(c)) / k).clamp(30.0, 600.0);
                    if let Some(s) = self.wb.sheets.get_mut(self.sheet) {
                        s.col_widths.insert(c, w);
                    }
                } else if let Some(r) = self.dragging_row {
                    let h = ((p.y - row_y(r)) / k).clamp(8.0, 600.0);
                    if let Some(s) = self.wb.sheets.get_mut(self.sheet) {
                        s.row_heights.insert(r, h);
                    }
                } else if let Some(cell) = to_cell(p) {
                    if resp.drag_started() || resp.clicked() {
                        self.commit();
                        let shift = ui.input(|i| i.modifiers.shift);
                        self.cur = cell;
                        if !shift {
                            self.anchor = cell;
                        }
                    } else if resp.dragged() {
                        self.cur = cell;
                    }
                } else if resp.clicked() && p.y < top + row_hd && p.x >= left + head_w {
                    // Clic sur une lettre de colonne : toute la colonne.
                    if let Some(c) = to_col(p.x) {
                        self.commit();
                        self.anchor = CellRef::new(0, c);
                        self.cur = CellRef::new(used_r.max(1) - 1, c);
                    }
                } else if resp.clicked() && p.x < left + head_w && p.y >= top + row_hd {
                    let r = to_row(p.y);
                    if r >= 0 {
                        self.commit();
                        self.anchor = CellRef::new(r as u32, 0);
                        self.cur = CellRef::new(r as u32, used_c.max(1) - 1);
                    }
                }
            }
            if resp.drag_stopped() {
                self.dragging_col = None;
                self.dragging_row = None;
            }
            // Double-clic sur le bord d'une ligne : hauteur ajustée au contenu.
            let fit = resp
                .interact_pointer_pos()
                .filter(|p| resp.double_clicked() && p.x < left + head_w && p.y >= top + row_hd)
                .and_then(|p| row_border(p.y));
            if let Some(r) = fit {
                let ctx = ui.ctx().clone();
                self.snapshot();
                self.fit_row(&ctx, r);
            } else if resp.double_clicked()
                && self.dragging_col.is_none()
                && on_filter_button.is_none()
                && resp
                    .interact_pointer_pos()
                    .is_some_and(|p| p.x >= left + head_w)
            {
                self.anchor = self.cur;
                self.start_edit(None);
            }
            // Clic droit ou appui long : la cellule (ou l'en-tête) est sélectionnée,
            // puis son menu.
            if resp.secondary_clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                if let Some(cell) = to_cell(p) {
                    if !sel_contains(sel, cell) {
                        self.commit();
                        self.cur = cell;
                        self.anchor = cell;
                    }
                } else if p.y < top + row_hd && p.x >= left + head_w {
                    if let Some(c) = to_col(p.x) {
                        self.commit();
                        self.anchor = CellRef::new(0, c);
                        self.cur = CellRef::new(used_r.max(1) - 1, c);
                    }
                } else if p.x < left + head_w && p.y >= top + row_hd {
                    let r = to_row(p.y);
                    if r >= 0 {
                        self.commit();
                        self.anchor = CellRef::new(r as u32, 0);
                        self.cur = CellRef::new(r as u32, used_c.max(1) - 1);
                    }
                }
            }
            let mut choisie = None;
            resp.context_menu(|ui| choisie = self.menu_cellule(ui));
            if let Some(a) = choisie {
                let ctx = ui.ctx().clone();
                self.perform(&ctx, a);
            }
            if resp.clicked() || resp.drag_started() {
                resp.request_focus();
            }

            // Éditeur dans la cellule
            if self.edit.is_some() {
                self.cell_editor(ui, ar);
            }

            // Garder la cellule active visible, à droite et sous les volets figés.
            if std::mem::take(&mut self.voir_cellule)
                || ui.input(|i| {
                    i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
                })
            {
                let (x0, x1) = if self.cur.col < fc {
                    (left + band_x, left + band_x + 1.0)
                } else {
                    (ar.left() - band_x, ar.right())
                };
                let (y0, y1) = if self.cur.row < fr {
                    (top + band_y, top + band_y + 1.0)
                } else {
                    (ar.top() - band_y, ar.bottom())
                };
                ui.scroll_to_rect(
                    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                    None,
                );
            }
        });
        self.grid_offset = sortie.state.clamped_offset();
        // Au doigt, glisser dans la grille la fait défiler (l'appui long sélectionne).
        crate::tactile::zone_defilement(ui.ctx(), sortie.inner_rect);
    }

    /// Clavier de la grille (quand aucune saisie n'est en cours).
    fn keys(&mut self, ctx: &egui::Context) {
        // Le clavier va à la grille si elle a le focus, ou si rien d'autre ne l'a.
        let focused = ctx.memory(|m| m.focused());
        if self.edit.is_some() || focused.is_some_and(|f| Some(f) != self.grid_id) {
            return;
        }
        let mut events = Vec::new();
        ctx.input(|i| events.clone_from(&i.events));
        for ev in events {
            // Remplissage instantané proposé : Entrée l'accepte, Échap l'annule,
            // toute autre touche le retire.
            if self.flash.is_some() {
                match &ev {
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        ..
                    } => {
                        self.accept_flash();
                        continue;
                    }
                    egui::Event::Key {
                        key: Key::Escape,
                        pressed: true,
                        ..
                    } => {
                        self.flash = None;
                        continue;
                    }
                    egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) => {
                        self.flash = None;
                    }
                    _ => {}
                }
            }
            match ev {
                egui::Event::Copy => self.perform_once(ctx, CalcAction::Copy),
                egui::Event::Cut => self.perform_once(ctx, CalcAction::Cut),
                egui::Event::Paste(text) => {
                    let special = self.paste_request.is_some_and(|(s, _)| s);
                    self.paste_request = None;
                    self.paste_text(ctx, &text, special);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let cmd = modifiers.command;
                    let shift = modifiers.shift;
                    match key {
                        Key::ArrowDown if modifiers.alt => self.open_filter_at_cursor(ctx),
                        Key::ArrowDown => self.move_by(1, 0, shift),
                        Key::ArrowUp => self.move_by(-1, 0, shift),
                        Key::ArrowLeft => self.move_by(0, -1, shift),
                        Key::ArrowRight => self.move_by(0, 1, shift),
                        Key::Enter => self.move_by(if shift { -1 } else { 1 }, 0, false),
                        Key::Tab => self.move_by(0, if shift { -1 } else { 1 }, false),
                        Key::PageDown => self.move_by(25, 0, shift),
                        Key::PageUp => self.move_by(-25, 0, shift),
                        Key::Home => {
                            self.cur = CellRef::new(if cmd { 0 } else { self.cur.row }, 0);
                            if !shift {
                                self.anchor = self.cur;
                            }
                        }
                        Key::F2 => self.start_edit(None),
                        Key::F3 if shift => self.perform_once(ctx, CalcAction::FormulaWizard),
                        Key::Escape => {
                            self.qa = None;
                        }
                        Key::Delete | Key::Backspace => self.clear_selection(),
                        Key::Z if cmd && shift => self.perform_once(ctx, CalcAction::Redo),
                        Key::Z if cmd => self.perform_once(ctx, CalcAction::Undo),
                        Key::Y if cmd => self.perform_once(ctx, CalcAction::Redo),
                        Key::C if cmd => self.perform_once(ctx, CalcAction::Copy),
                        Key::X if cmd => self.perform_once(ctx, CalcAction::Cut),
                        Key::V if cmd && shift => {
                            self.perform_once(ctx, CalcAction::PasteSpecial);
                        }
                        Key::V if cmd => self.perform_once(ctx, CalcAction::Paste),
                        Key::B if cmd => self.perform_once(ctx, CalcAction::Bold),
                        Key::I if cmd => self.perform_once(ctx, CalcAction::Italic),
                        Key::D if cmd => self.perform_once(ctx, CalcAction::FillDown),
                        Key::A if cmd => self.perform_once(ctx, CalcAction::SelectAll),
                        Key::E if cmd => self.perform_once(ctx, CalcAction::FlashFill),
                        Key::L if cmd && shift => self.perform_once(ctx, CalcAction::AutoFilter),
                        Key::Q if modifiers.ctrl && !modifiers.mac_cmd => {
                            self.perform_once(ctx, CalcAction::QuickAnalysis);
                        }
                        _ => {}
                    }
                }
                // Taper un caractère commence la saisie, comme dans un tableur.
                egui::Event::Text(t) if !t.chars().all(char::is_control) => {
                    self.anchor = self.cur;
                    self.start_edit(Some(t));
                    break;
                }
                _ => {}
            }
        }
    }

    /// Alt+Bas sur l'en-tête d'un tableau filtré : ouvre le menu du filtre.
    fn open_filter_at_cursor(&mut self, ctx: &egui::Context) {
        let Some(af) = self
            .wb
            .sheets
            .get(self.sheet)
            .and_then(|s| s.auto_filter.as_ref())
        else {
            return;
        };
        let r = af.range;
        if self.cur.row == r.start.row && (r.start.col..=r.end.col).contains(&self.cur.col) {
            let pos = ctx.content_rect().center() - Vec2::new(120.0, 150.0);
            self.open_filter_popup(ctx, self.cur.col, pos);
        }
    }

    /// Bandeau « La colonne se présente » : format et formule proposés pour
    /// l'intitulé qu'on vient de taper.
    fn presente_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.presente else { return };
        // Feuille changée, intitulé retapé ou effacé, annulation : on retire.
        if p.sheet != self.sheet
            || self.wb.input(p.sheet, p.entete).trim() != p.intitule
            || self.flash.is_some()
        {
            self.presente = None;
            return;
        }
        let intitule = p.intitule.clone();
        let mut parts = Vec::new();
        if let Some((f, zone)) = p.format {
            let format = match f {
                FormatPresente::Monetaire => tr("monétaire"),
                FormatPresente::Date => tr("date"),
                FormatPresente::Entier => tr("nombre entier"),
                FormatPresente::Pourcentage => tr("pourcentage"),
            };
            let plage = zone.to_string();
            parts.push(trf!("format {format} ({plage})", format, plage));
        }
        if let Some(formule) = p.premiere_formule() {
            let n = p.lignes_calcul();
            parts.push(if n == 1 {
                trf!("formule {formule} sur 1 ligne", formule)
            } else {
                trf!("formule {formule} recopiée sur {n} lignes", formule, n)
            });
        }
        let detail = parts.join(" + ");
        let mut appliquer = false;
        let mut fermer = false;
        egui::Area::new(egui::Id::unique("calc-colonne-presente"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -90.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(trf!(
                            "💡 La colonne « {intitule} » se présente : {detail}",
                            intitule,
                            detail
                        ));
                        if ui
                            .button(tr("Appliquer"))
                            .on_hover_text(tr("Une seule étape d'annulation (Ctrl+Z)"))
                            .clicked()
                        {
                            appliquer = true;
                        }
                        if ui.button(tr("Non merci")).clicked() {
                            fermer = true;
                        }
                    });
                });
            });
        if appliquer {
            if let Some(p) = self.presente.take() {
                self.snapshot();
                self.wb.presenter_colonne(&p);
                // La colonne prête, le tableau peut se compléter à son tour.
                self.proposer_completion(CellRef::new(p.entete.row + 1, p.entete.col), false);
                self.toast = Some((
                    trf!(
                        "La colonne « {intitule} » est prête (Ctrl+Z pour annuler)",
                        intitule
                    ),
                    self.now,
                    false,
                ));
            }
        } else if fermer {
            self.presente = None;
        }
    }

    /// « Le tableau se complète » : cherche quoi proposer pour le tableau qui
    /// contient `at`. `au_bout` : seulement si `at` est sur la dernière ligne
    /// de la liste (on vient de l'allonger) et que cette ligne est remplie dans
    /// les colonnes à totaliser.
    fn proposer_completion(&mut self, at: CellRef, au_bout: bool) {
        self.complete = None;
        if !self.tableau_complete {
            return;
        }
        let Some(p) = self
            .wb
            .tableau_qui_se_complete(self.sheet, at, self.lignes_visibles)
        else {
            return;
        };
        // Au bout de la liste, et la ligne finie (pas au milieu de sa saisie).
        let ligne_finie = p.totaux.iter().all(|&(c, _)| {
            !self
                .wb
                .input(self.sheet, CellRef::new(p.fin, c))
                .trim()
                .is_empty()
        });
        if (au_bout && (at.row != p.fin || !ligne_finie))
            || self
                .completes_refuses
                .contains(&(p.sheet, p.entete, p.gauche))
        {
            return;
        }
        self.complete = Some(p);
    }

    /// Bandeau « Le tableau se complète » : ligne de total et en-tête figé.
    fn complete_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.complete else { return };
        // Feuille changée, autre proposition, saisie en cours : on retire.
        if p.sheet != self.sheet || self.presente.is_some() || self.flash.is_some() {
            self.complete = None;
            return;
        }
        let mut parts = Vec::new();
        if let Some((cellule, formule)) = p.premiere_formule() {
            let ligne = p.ligne_total() + 1;
            let (s, m) = p.sommes_et_moyennes();
            let cellule = cellule.to_string();
            parts.push(match (s, m) {
                (1, 0) | (0, 1) => trf!(
                    "ligne de total en ligne {ligne} ({cellule} : {formule})",
                    ligne,
                    cellule,
                    formule
                ),
                _ => {
                    let n = s + m;
                    trf!(
                        "ligne de total en ligne {ligne} ({n} colonnes, dont {cellule} : {formule})",
                        ligne,
                        n,
                        cellule,
                        formule
                    )
                }
            });
        }
        if p.figer {
            parts.push(tr("en-tête figé pour le garder à l'écran").to_string());
        }
        let detail = parts.join(" + ");
        let mut appliquer = false;
        let mut fermer = false;
        egui::Area::new(egui::Id::unique("calc-tableau-complete"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -90.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(trf!("💡 Le tableau se complète : {detail}", detail));
                        if ui
                            .button(tr("Compléter"))
                            .on_hover_text(tr("Une seule étape d'annulation (Ctrl+Z)"))
                            .clicked()
                        {
                            appliquer = true;
                        }
                        if ui
                            .button(tr("Non merci"))
                            .on_hover_text(tr(
                                "Ne plus le proposer pour ce tableau pendant cette séance",
                            ))
                            .clicked()
                        {
                            fermer = true;
                        }
                    });
                });
            });
        if appliquer {
            if let Some(p) = self.complete.take() {
                self.snapshot();
                self.wb.completer_tableau(&p, tr("Total"));
                // La ligne de total posée, ce qui la suit peut se proposer.
                if let Some((cellule, _)) = p.premiere_formule() {
                    self.proposer_suite(cellule, true);
                }
                let msg = if p.totaux.is_empty() {
                    tr("L'en-tête reste à l'écran (Ctrl+Z pour annuler)").to_string()
                } else {
                    let ligne = p.ligne_total() + 1;
                    trf!(
                        "Le tableau a sa ligne de total en ligne {ligne} (Ctrl+Z pour annuler)",
                        ligne
                    )
                };
                self.toast = Some((msg, self.now, false));
            }
        } else if fermer && let Some(p) = self.complete.take() {
            self.completes_refuses.insert((p.sheet, p.entete, p.gauche));
        }
    }

    /// « Le total qui se nomme » : cherche les lignes à proposer sous le total
    /// du tableau qui contient `at`. Sans `force`, seulement quand on vient
    /// d'écrire dans la ligne de total ou dans l'en-tête.
    fn proposer_suite(&mut self, at: CellRef, force: bool) {
        self.suite = None;
        if !self.tableau_complete {
            return;
        }
        let Some(p) = self
            .wb
            .suite_du_total(self.sheet, at, crate::tr::lang().code())
        else {
            return;
        };
        if (!force && at.row != p.ligne_total && at.row != p.entete)
            || self
                .suites_refusees
                .contains(&(p.sheet, p.ligne_total, p.gauche))
        {
            return;
        }
        self.suite = Some(p);
    }

    /// Bandeau « Le total qui se nomme » : TVA et TTC, reste à payer, écart.
    fn suite_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.suite else { return };
        if p.sheet != self.sheet
            || self.presente.is_some()
            || self.flash.is_some()
            || self.complete.is_some()
        {
            self.suite = None;
            return;
        }
        let lignes = p
            .lignes
            .iter()
            .map(|l| match (l.genre, l.taux) {
                (GenreSuite::Tva, Some((_, t))) => {
                    let taux = format!("{}\u{a0}%", (t * 100.0).round());
                    let intitule = &l.intitule;
                    trf!("{intitule} à {taux}", intitule, taux)
                }
                _ => l.intitule.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let ligne = p.ligne_total + 2;
        let detail = p
            .lignes
            .iter()
            .map(|l| match l.genre {
                GenreSuite::Tva => tr("le taux se change dans sa propre cellule"),
                GenreSuite::Ttc => tr("total toutes taxes comprises"),
                GenreSuite::ResteAPayer => tr("ce qui reste dû une fois déduit ce qui est payé"),
                GenreSuite::Ecart => tr("réel moins prévu"),
            })
            .collect::<Vec<_>>()
            .join(" · ");
        let mut appliquer = false;
        let mut fermer = false;
        egui::Area::new(egui::Id::unique("calc-total-se-nomme"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -150.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(trf!(
                            "💡 Sous le total, à partir de la ligne {ligne} : {lignes}",
                            ligne,
                            lignes
                        ))
                        .on_hover_text(detail);
                        if ui
                            .button(tr("Ajouter"))
                            .on_hover_text(tr("Une seule étape d'annulation (Ctrl+Z)"))
                            .clicked()
                        {
                            appliquer = true;
                        }
                        if ui
                            .button(tr("Non merci"))
                            .on_hover_text(tr(
                                "Ne plus le proposer pour ce tableau pendant cette séance",
                            ))
                            .clicked()
                        {
                            fermer = true;
                        }
                    });
                });
            });
        if appliquer {
            if let Some(p) = self.suite.take() {
                self.snapshot();
                self.wb.nommer_la_suite(&p);
                let n = p.lignes.len();
                let msg = if n == 1 {
                    let intitule = p.lignes[0].intitule.clone();
                    trf!(
                        "Ligne « {intitule} » ajoutée sous le total (Ctrl+Z pour annuler)",
                        intitule
                    )
                } else {
                    trf!("{n} lignes ajoutées sous le total (Ctrl+Z pour annuler)", n)
                };
                self.toast = Some((msg, self.now, false));
            }
        } else if fermer && let Some(p) = self.suite.take() {
            self.suites_refusees
                .insert((p.sheet, p.ligne_total, p.gauche));
        }
    }

    /// Bandeau du remplissage instantané proposé.
    fn flash_hint_ui(&mut self, ctx: &egui::Context) {
        let Some(f) = &self.flash else { return };
        if f.sheet != self.sheet {
            self.flash = None;
            return;
        }
        let n = f.cells.len();
        let mut accept = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("calc-flash-hint"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -90.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(trf!(
                            "⚡ Remplissage instantané : {n} cellules proposées — Entrée pour accepter, Échap pour annuler",
                            n
                        ));
                        if ui.button(tr("Accepter")).clicked() {
                            accept = true;
                        }
                        if ui.button(tr("Annuler")).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if accept {
            self.accept_flash();
        } else if cancel {
            self.flash = None;
        }
    }

    fn functions_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(tr("Fonctions"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✕").clicked() {
                    self.functions_open = false;
                }
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.function_filter)
                .hint_text(tr("Chercher : somme, date, texte…")),
        );
        ui.label(
            RichText::new(tr(
                "Cliquez pour insérer dans la cellule active. Les arguments se séparent par « ; ».",
            ))
            .small()
            .weak(),
        );
        let q = varium_core::merge::normalize(&self.function_filter);
        let mut insert = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                for f in varium_calc::functions() {
                    let hay = varium_core::merge::normalize(&format!(
                        "{} {} {}",
                        f.fr, f.en, f.description
                    ));
                    if !q.is_empty() && !hay.contains(&q) {
                        continue;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(RichText::new(f.fr).monospace().strong()).clicked() {
                            insert = Some(f.fr);
                        }
                        ui.label(RichText::new(format!("({})", f.en)).small().weak());
                    });
                    ui.label(RichText::new(f.syntax).monospace().small());
                    ui.label(RichText::new(f.description).small());
                    ui.add_space(4.0);
                }
            });
        if let Some(name) = insert {
            let mut t = self.edit.take().unwrap_or_default();
            if t.is_empty() {
                t.push('=');
            }
            t.push_str(name);
            t.push('(');
            self.edit = Some(t);
            self.focus_edit = true;
        }
    }

    fn chart_panel(&mut self, ui: &mut egui::Ui) {
        let Some(chart) = &mut self.chart else { return };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading(tr("Graphique"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.small_button("✕").clicked();
            });
        });
        ui.horizontal_wrapped(|ui| {
            for k in ChartKind::ALL {
                ui.selectable_value(&mut chart.kind, k, k.label());
            }
        });
        let mut keep = None;
        let kept = self.wb.sheets.get(chart.sheet).is_some_and(|s| {
            s.charts
                .iter()
                .any(|c| c.range == chart.range && c.kind == chart.kind.key())
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(trf!("Données : {range}", range = chart.range.name())).weak());
            if ui.small_button(tr("Prendre la sélection")).clicked() {
                chart.range = Range::new(self.anchor, self.cur);
                chart.sheet = self.sheet;
            }
            let mut on = kept;
            if ui
                .checkbox(&mut on, tr("Garder avec la feuille"))
                .on_hover_text(tr(
                    "Le graphique est enregistré dans le classeur et réapparaît avec la feuille",
                ))
                .changed()
            {
                keep = Some(on);
            }
        });
        if let Some(on) = keep {
            let (sheet, kind, range) = (chart.sheet, chart.kind, chart.range);
            self.snapshot();
            if let Some(sh) = self.wb.sheets.get_mut(sheet) {
                if on {
                    // Un seul graphique par feuille : le nouveau remplace l'ancien.
                    sh.charts = vec![varium_calc::SheetChart {
                        kind: kind.key().to_string(),
                        range,
                        title: String::new(),
                    }];
                } else {
                    sh.charts.retain(|c| c.range != range);
                }
            }
        }
        if close {
            self.chart = None;
            return;
        }
        let Some(chart) = self.chart.as_ref() else {
            return;
        };
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(
                ui.available_width(),
                (ui.available_height() - 10.0).max(200.0),
            ),
            Sense::hover(),
        );
        if chart.kind == ChartKind::Gantt {
            let tasks = self.wb.gantt_tasks(chart.sheet, chart.range);
            draw_gantt(ui, rect, &tasks, varium_calc::today_serial());
        } else {
            let data = chart_data(&self.wb, chart.sheet, chart.range);
            draw_chart(ui, rect, chart.kind, &data);
        }
    }

    // ---------------- Mise en forme conditionnelle ----------------

    fn open_cond_dialog(&mut self) {
        let range = self.selection();
        // Règle existante sur la sélection : on l'ouvre ; sinon une nouvelle.
        let existing = self.wb.sheets.get(self.sheet).and_then(|s| {
            s.cond_formats
                .iter()
                .position(|cf| ranges_meet(cf.range, range))
        });
        self.cond_dialog = Some(match existing {
            Some(i) => CondDialog::edit(i, &self.wb.sheets[self.sheet].cond_formats[i]),
            None => CondDialog::new(range),
        });
    }

    fn cond_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.cond_dialog.take() else {
            return;
        };
        let mut open = true;
        let mut action: Option<CondAction> = None;
        let rules: Vec<CondFormat> = self
            .wb
            .sheets
            .get(self.sheet)
            .map(|s| s.cond_formats.clone())
            .unwrap_or_default();
        let selection = self.selection();
        crate::tactile::fenetre(egui::Window::new(tr("Mise en forme conditionnelle")), ctx)
            .id(egui::Id::unique("calc-cond-dialog"))
            .open(&mut open)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        tr("Les règles s'appliquent dans l'ordre : la première condition vérifiée donne son style ; \
                         les échelles de couleurs et les barres de données s'y ajoutent."),
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                if rules.is_empty() {
                    ui.label(RichText::new(tr("Aucune règle sur cette feuille.")).italics());
                }
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .id_salt("calc-cond-list")
                    .show(ui, |ui| {
                        for (i, cf) in rules.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let current = dlg.editing == Some(i);
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::new(54.0, 18.0), Sense::hover());
                                paint_cond_preview(ui, r, cf);
                                let text = format!(
                                    "{}. {} — {}",
                                    i + 1,
                                    cf.rule.describe(),
                                    cf.range.name()
                                );
                                if ui.selectable_label(current, text).clicked() {
                                    action = Some(CondAction::Select(i));
                                }
                                if ui
                                    .add_enabled(i > 0, egui::Button::new("⬆").small())
                                    .on_hover_text(tr("Monter (appliquée plus tôt)"))
                                    .clicked()
                                {
                                    action = Some(CondAction::Move(i, i - 1));
                                }
                                if ui
                                    .add_enabled(i + 1 < rules.len(), egui::Button::new("⬇").small())
                                    .on_hover_text(tr("Descendre"))
                                    .clicked()
                                {
                                    action = Some(CondAction::Move(i, i + 1));
                                }
                                if ui
                                    .small_button("🗑")
                                    .on_hover_text(tr("Supprimer la règle"))
                                    .clicked()
                                {
                                    action = Some(CondAction::Delete(i));
                                }
                            });
                        }
                    });
                ui.separator();
                ui.strong(match dlg.editing {
                    Some(i) => trf!("Modifier la règle {v}", v = i + 1),
                    None => tr("Nouvelle règle").to_string(),
                });
                egui::Grid::new("calc-cond-form")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr("Plage"));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut dlg.range_text)
                                    .desired_width(120.0)
                                    .hint_text("A1:B10"),
                            );
                            if ui.small_button(tr("Sélection actuelle")).clicked() {
                                dlg.range_text = selection.name();
                            }
                            if varium_calc::Range::parse(&dlg.range_text).is_none() {
                                ui.label(
                                    RichText::new(tr("plage invalide"))
                                        .color(Color32::from_rgb(0xD0, 0x30, 0x2A)),
                                );
                            }
                        });
                        ui.end_row();
                        ui.label(tr("Condition"));
                        let mut kind = rule_kind(&dlg.draft.rule);
                        egui::ComboBox::from_id_salt("calc-cond-kind")
                            .width(260.0)
                            .selected_text(tr(RULE_KINDS[kind]))
                            .show_ui(ui, |ui| {
                                for (k, label) in RULE_KINDS.iter().enumerate() {
                                    ui.selectable_value(&mut kind, k, tr(label));
                                }
                            });
                        if kind != rule_kind(&dlg.draft.rule) {
                            dlg.draft.rule = rule_for_kind(kind, &dlg.draft.rule);
                        }
                        ui.end_row();
                        rule_params_ui(ui, &mut dlg.draft.rule);
                        if dlg.draft.rule.has_style() {
                            style_ui(ui, &mut dlg.draft.style);
                        }
                        ui.label(tr("Aperçu"));
                        let (r, _) = ui.allocate_exact_size(Vec2::new(220.0, 26.0), Sense::hover());
                        paint_cond_preview(ui, r, &dlg.draft);
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let valid = varium_calc::Range::parse(&dlg.range_text).is_some();
                    match dlg.editing {
                        Some(i) => {
                            if ui
                                .add_enabled(valid, egui::Button::new(tr("Enregistrer la règle")))
                                .clicked()
                            {
                                action = Some(CondAction::Save(i));
                            }
                            if ui.button(tr("Ajouter comme nouvelle règle")).clicked() && valid {
                                action = Some(CondAction::Add);
                            }
                        }
                        None => {
                            if ui
                                .add_enabled(valid, egui::Button::new(tr("Ajouter la règle")))
                                .clicked()
                            {
                                action = Some(CondAction::Add);
                            }
                        }
                    }
                    if ui.button(tr("Nouvelle règle")).clicked() {
                        action = Some(CondAction::New);
                    }
                });
            });
        if let Some(a) = action {
            let mut draft = dlg.draft.clone();
            if let Some(r) = varium_calc::Range::parse(&dlg.range_text) {
                draft.range = r;
            }
            match a {
                CondAction::Select(i) => {
                    if let Some(cf) = rules.get(i) {
                        dlg = CondDialog::edit(i, cf);
                    }
                }
                CondAction::New => dlg = CondDialog::new(selection),
                CondAction::Add => {
                    self.snapshot();
                    if let Some(s) = self.wb.sheets.get_mut(self.sheet) {
                        s.cond_formats.push(draft.clone());
                        dlg = CondDialog::edit(s.cond_formats.len() - 1, &draft);
                    }
                }
                CondAction::Save(i) => {
                    self.snapshot();
                    if let Some(slot) = self
                        .wb
                        .sheets
                        .get_mut(self.sheet)
                        .and_then(|s| s.cond_formats.get_mut(i))
                    {
                        *slot = draft;
                    }
                }
                CondAction::Move(from, to) => {
                    self.snapshot();
                    if let Some(s) = self.wb.sheets.get_mut(self.sheet)
                        && from < s.cond_formats.len()
                        && to < s.cond_formats.len()
                    {
                        s.cond_formats.swap(from, to);
                        dlg.editing = match dlg.editing {
                            Some(e) if e == from => Some(to),
                            Some(e) if e == to => Some(from),
                            e => e,
                        };
                    }
                }
                CondAction::Delete(i) => {
                    self.snapshot();
                    if let Some(s) = self.wb.sheets.get_mut(self.sheet)
                        && i < s.cond_formats.len()
                    {
                        s.cond_formats.remove(i);
                        dlg.editing = match dlg.editing {
                            Some(e) if e == i => None,
                            Some(e) if e > i => Some(e - 1),
                            e => e,
                        };
                    }
                }
            }
        }
        if open {
            self.cond_dialog = Some(dlg);
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, at, error)) = self.toast.clone() else {
            return;
        };
        if ctx.input(|i| i.time) - at > 4.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::Area::new(egui::Id::unique("calc-toast"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -60.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let c = if error {
                        Color32::from_rgb(0xD0, 0x30, 0x2A)
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.label(RichText::new(msg).color(c));
                });
            });
    }
}

// ---------------------------------------------------------------- Pour se simplifier la vie

/// Remplissage instantané proposé : valeurs en gris, Entrée pour accepter.
struct FlashPreview {
    sheet: usize,
    cells: BTreeMap<CellRef, String>,
}

/// Liste des fonctions proposées pendant la saisie d'une formule.
#[derive(Default)]
struct FxPopup {
    /// Élément choisi (flèches haut et bas).
    selected: usize,
    /// Texte pour lequel la liste a été fermée (Échap).
    dismissed: Option<String>,
}

/// Boîte « Collage spécial ».
struct PasteDialog {
    clip: Clip,
    opts: PasteOptions,
    /// Le texte vient d'une autre application.
    external: bool,
}

/// Les choix de l'analyse rapide.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QaChoice {
    Format(QuickFormat),
    Total(QuickTotal),
    Chart(ChartKind),
    Table,
}

struct QuickAnalysisState {
    range: Range,
    sheet: usize,
    tab: usize,
    /// Position du bouton (coin bas droit de la sélection).
    anchor: Pos2,
    /// Le menu vient d'être ouvert (le clic qui l'ouvre ne le ferme pas).
    opened_at: f64,
}

/// Menu d'un bouton de filtre (en-tête d'un tableau).
struct FilterPopup {
    col: u32,
    pos: Pos2,
    search: String,
    /// Valeurs affichées et cochées.
    values: Vec<(String, usize, bool)>,
    /// Condition : indice dans `FILTER_KINDS`.
    kind: usize,
    value: String,
    value2: String,
    opened_at: f64,
}

/// Conditions proposées dans le menu d'un filtre.
const FILTER_KINDS: [&str; 15] = [
    n_("Aucune condition"),
    n_("égal à"),
    n_("différent de"),
    n_("supérieur à"),
    n_("supérieur ou égal à"),
    n_("inférieur à"),
    n_("inférieur ou égal à"),
    n_("entre"),
    n_("contient"),
    n_("ne contient pas"),
    n_("commence par"),
    n_("finit par"),
    n_("les 10 premiers"),
    n_("au-dessus de la moyenne"),
    n_("au-dessous de la moyenne"),
];

fn filter_kind(c: Option<&FilterCondition>) -> (usize, String, String) {
    use FilterCondition as F;
    let s = String::new;
    match c {
        None => (0, s(), s()),
        Some(F::Compare { op, value, value2 }) => {
            let k = match op {
                CompareOp::Eq => 1,
                CompareOp::Ne => 2,
                CompareOp::Gt => 3,
                CompareOp::Ge => 4,
                CompareOp::Lt => 5,
                CompareOp::Le => 6,
                CompareOp::Between | CompareOp::NotBetween => 7,
            };
            (k, value.clone(), value2.clone())
        }
        Some(F::Contains { text }) => (8, text.clone(), s()),
        Some(F::NotContains { text }) => (9, text.clone(), s()),
        Some(F::BeginsWith { text }) => (10, text.clone(), s()),
        Some(F::EndsWith { text }) => (11, text.clone(), s()),
        Some(F::Top { n, .. }) => (12, n.to_string(), s()),
        Some(F::AboveAverage) => (13, s(), s()),
        Some(F::BelowAverage) => (14, s(), s()),
    }
}

fn filter_condition(kind: usize, value: &str, value2: &str) -> Option<FilterCondition> {
    use FilterCondition as F;
    let cmp = |op| {
        (!value.trim().is_empty()).then(|| F::Compare {
            op,
            value: value.trim().to_string(),
            value2: value2.trim().to_string(),
        })
    };
    let text = || value.to_string();
    match kind {
        1 => cmp(CompareOp::Eq),
        2 => cmp(CompareOp::Ne),
        3 => cmp(CompareOp::Gt),
        4 => cmp(CompareOp::Ge),
        5 => cmp(CompareOp::Lt),
        6 => cmp(CompareOp::Le),
        7 => cmp(CompareOp::Between),
        8 if !value.is_empty() => Some(F::Contains { text: text() }),
        9 if !value.is_empty() => Some(F::NotContains { text: text() }),
        10 if !value.is_empty() => Some(F::BeginsWith { text: text() }),
        11 if !value.is_empty() => Some(F::EndsWith { text: text() }),
        12 => Some(F::Top {
            n: value.trim().parse().unwrap_or(10).clamp(1, 1_000_000),
            bottom: false,
        }),
        13 => Some(F::AboveAverage),
        14 => Some(F::BelowAverage),
        _ => None,
    }
}

/// Assistant de formule.
struct Wizard {
    sheet: usize,
    /// Cellule qui recevra la formule.
    target: CellRef,
    category: Option<FunctionCategory>,
    search: String,
    func: Option<&'static FunctionInfo>,
    args: Vec<String>,
    /// Argument rempli par la sélection de la grille.
    active: Option<usize>,
    /// Sélection à l'image précédente.
    last_sel: Range,
}

fn category_label(c: FunctionCategory) -> &'static str {
    match c {
        FunctionCategory::Math => tr("Mathématiques"),
        FunctionCategory::Statistics => tr("Statistiques"),
        FunctionCategory::Logic => tr("Logique"),
        FunctionCategory::Text => tr("Texte"),
        FunctionCategory::Date => tr("Date et heure"),
        FunctionCategory::Lookup => tr("Recherche"),
        FunctionCategory::Finance => tr("Finances"),
        FunctionCategory::Information => tr("Information"),
    }
}

/// Le nom d'identifiant (fonction) qui finit `text`, s'il suit `=`, un
/// opérateur, `(` ou `;`.
fn trailing_ident(text: &str) -> Option<&str> {
    if !text.starts_with('=') {
        return None;
    }
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '.' || *c == '_')
        .last()
        .map(|(i, _)| i)?;
    let ident = &text[start..];
    let before = text[..start].chars().next_back()?;
    // Pas une référence (A1, B12, la fin de A:C) ni un nombre.
    let is_ref = varium_calc::CellRef::parse(ident).is_some()
        || ident.chars().next().is_some_and(|c| c.is_ascii_digit())
        || (before == ':' && varium_calc::col_index(ident).is_some());
    let in_string = text[..start].matches('"').count() % 2 == 1;
    (!is_ref && !in_string && "=+-*/^&<>(;: ".contains(before)).then_some(ident)
}

/// La barre de formule ou la saisie dans une cellule (les accessoires du clavier
/// leur proposent les signes et les fonctions).
pub fn champ_formule(id: egui::Id) -> bool {
    id == egui::Id::unique("calc-formula-bar") || id == egui::Id::unique("calc-cell-edit")
}

/// Fonctions dont le nom (français ou anglais) commence par `ident`.
fn function_matches(ident: &str) -> Vec<&'static FunctionInfo> {
    let q = varium_core::merge::normalize(ident).to_uppercase();
    if q.is_empty() {
        return Vec::new();
    }
    let norm = |s: &str| varium_core::merge::normalize(s).to_uppercase();
    let mut out: Vec<&'static FunctionInfo> = varium_calc::functions()
        .iter()
        .filter(|f| norm(f.fr).starts_with(&q))
        .collect();
    for f in varium_calc::functions() {
        if norm(f.en).starts_with(&q) && !out.iter().any(|o| o.fr == f.fr) {
            out.push(f);
        }
    }
    out.truncate(10);
    out
}

/// Fonction dont la parenthèse est ouverte à la fin de `text`, et numéro de
/// l'argument en cours.
fn open_call(text: &str) -> Option<(&'static FunctionInfo, usize)> {
    if !text.starts_with('=') {
        return None;
    }
    let mut stack: Vec<(Option<&'static FunctionInfo>, usize)> = Vec::new();
    let mut in_str = false;
    let mut ident_start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if c == '"' {
            in_str = !in_str;
            ident_start = None;
            continue;
        }
        if in_str {
            continue;
        }
        if c.is_alphanumeric() || c == '.' || c == '_' {
            ident_start.get_or_insert(i);
            continue;
        }
        match c {
            '(' => {
                let f = ident_start.and_then(|s| varium_calc::function_info(&text[s..i]));
                stack.push((f, 0));
            }
            ')' => {
                stack.pop();
            }
            ';' => {
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
            }
            _ => {}
        }
        ident_start = None;
    }
    stack.into_iter().rev().find_map(|(f, k)| f.map(|f| (f, k)))
}

/// Syntaxe d'une fonction, l'argument en cours en gras.
fn syntax_job(ui: &egui::Ui, f: &FunctionInfo, current: usize) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = FontId::monospace(12.5);
    let normal = ui.visuals().text_color();
    let strong = ui.visuals().strong_text_color();
    let fmt = |c: Color32, under: bool| egui::TextFormat {
        font_id: font.clone(),
        color: c,
        underline: if under {
            Stroke::new(1.0, c)
        } else {
            Stroke::NONE
        },
        ..Default::default()
    };
    job.append(&format!("{}(", f.fr), 0.0, fmt(normal, false));
    let args = f.arguments();
    let n = args.len();
    for (i, a) in args.iter().enumerate() {
        let on = i == current || (*a == "…" && current >= i) || (i + 1 == n && current >= n);
        job.append(a, 0.0, fmt(if on { strong } else { normal }, on));
        if i + 1 < n {
            job.append("; ", 0.0, fmt(normal, false));
        }
    }
    job.append(")", 0.0, fmt(normal, false));
    job
}

// ---------------------------------------------------------------- Formules en clair

fn number_text(n: f64) -> String {
    varium_calc::format_general(n)
}

/// Une liste « a, b et c ».
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => trf!("{list} et {last}", list = rest.join(", "), last),
    }
}

fn is_call(n: &FormulaNode) -> bool {
    matches!(n, FormulaNode::Call { .. })
}

/// Une sous-expression, entre parenthèses si sa priorité est plus faible.
fn operand_phrase(n: &FormulaNode, parent: BinOp, right: bool) -> String {
    let p = phrase(n);
    match n {
        FormulaNode::Binary(op, ..)
            if op.precedence() < parent.precedence()
                || (right && op.precedence() == parent.precedence()) =>
        {
            format!("({p})")
        }
        _ => p,
    }
}

/// Explication en clair d'une formule (sans majuscule initiale).
fn phrase(n: &FormulaNode) -> String {
    use FormulaNode as N;
    match n {
        N::Number(x) => number_text(*x),
        N::Text(s) => format!("« {s} »"),
        N::Bool(true) => tr("vrai").to_string(),
        N::Bool(false) => tr("faux").to_string(),
        N::Error(e) => e.code().to_string(),
        N::Missing => tr("(vide)").to_string(),
        N::Cell { sheet: None, cell } => cell.clone(),
        N::Cell {
            sheet: Some(sheet),
            cell,
        } => trf!("{cell} (feuille {sheet})", cell, sheet),
        N::Range {
            sheet: None,
            from,
            to,
        } => trf!("{from} à {to}", from, to),
        N::Range {
            sheet: Some(sheet),
            from,
            to,
        } => trf!("{from} à {to} (feuille {sheet})", from, to, sheet),
        N::Neg(x) => trf!("moins {x}", x = phrase(x)),
        N::Percent(x) => trf!("{x} %", x = phrase(x)),
        N::Binary(op, a, b) => {
            let fa = is_call(a);
            let (a, b) = (operand_phrase(a, *op, false), operand_phrase(b, *op, true));
            match op {
                BinOp::Add => trf!("{a} plus {b}", a, b),
                BinOp::Sub => trf!("{a} moins {b}", a, b),
                BinOp::Mul if fa => trf!("{a}, multipliée par {b}", a, b),
                BinOp::Mul => trf!("{a} multiplié par {b}", a, b),
                BinOp::Div if fa => trf!("{a}, divisée par {b}", a, b),
                BinOp::Div => trf!("{a} divisé par {b}", a, b),
                BinOp::Pow => trf!("{a} puissance {b}", a, b),
                BinOp::Concat => trf!("{a} suivi de {b}", a, b),
                BinOp::Eq => trf!("{a} est égal à {b}", a, b),
                BinOp::Ne => trf!("{a} est différent de {b}", a, b),
                BinOp::Lt => trf!("{a} est inférieur à {b}", a, b),
                BinOp::Gt => trf!("{a} est supérieur à {b}", a, b),
                BinOp::Le => trf!("{a} est inférieur ou égal à {b}", a, b),
                BinOp::Ge => trf!("{a} est supérieur ou égal à {b}", a, b),
            }
        }
        N::Call { name, info, args } => call_phrase(name, info.map(|i| i.fr), args),
    }
}

fn call_phrase(name: &str, fr: Option<&str>, args: &[FormulaNode]) -> String {
    let p: Vec<String> = args.iter().map(phrase).collect();
    let arg = |i: usize| -> String {
        p.get(i)
            .filter(|_| !matches!(args.get(i), Some(FormulaNode::Missing)))
            .cloned()
            .unwrap_or_default()
    };
    let has = |i: usize| !arg(i).is_empty();
    let all = join_and(&p);
    let (a, b, c) = (arg(0), arg(1), arg(2));
    match fr.unwrap_or("") {
        "SOMME" => trf!("somme de {all}", all),
        "MOYENNE" => trf!("moyenne de {all}", all),
        "MIN" => trf!("plus petite valeur de {all}", all),
        "MAX" => trf!("plus grande valeur de {all}", all),
        "NB" => trf!("nombre de valeurs numériques dans {all}", all),
        "NBVAL" => trf!("nombre de cellules non vides dans {all}", all),
        "NB.VIDE" => trf!("nombre de cellules vides dans {a}", a),
        "PRODUIT" => trf!("produit de {all}", all),
        "MEDIANE" => trf!("médiane de {all}", all),
        "SI" if has(2) => trf!("si {a}, alors {b}, sinon {c}", a, b, c),
        "SI" => trf!("si {a}, alors {b}", a, b),
        "SI.ERREUR" => trf!("{a}, ou {b} en cas d'erreur", a, b),
        "ET" => trf!("vrai si toutes ces conditions sont vraies : {all}", all),
        "OU" => trf!(
            "vrai si au moins une de ces conditions est vraie : {all}",
            all
        ),
        "NON" => trf!("le contraire de {a}", a),
        "ARRONDI" => trf!("{a} arrondi à {b} décimales", a, b),
        "ARRONDI.SUP" => trf!("{a} arrondi au-dessus à {b} décimales", a, b),
        "ARRONDI.INF" => trf!("{a} tronqué à {b} décimales", a, b),
        "ENT" => trf!("partie entière de {a}", a),
        "ABS" => trf!("valeur absolue de {a}", a),
        "RACINE" => trf!("racine carrée de {a}", a),
        "PUISSANCE" => trf!("{a} puissance {b}", a, b),
        "MOD" => trf!("reste de la division de {a} par {b}", a, b),
        "SOMME.SI" if has(2) => trf!(
            "somme des cellules de {c} dont la valeur dans {a} correspond à {b}",
            a,
            b,
            c
        ),
        "SOMME.SI" => trf!("somme des cellules de {a} qui correspondent à {b}", a, b),
        "NB.SI" => trf!("nombre de cellules de {a} qui correspondent à {b}", a, b),
        "MOYENNE.SI" if has(2) => trf!(
            "moyenne des cellules de {c} dont la valeur dans {a} correspond à {b}",
            a,
            b,
            c
        ),
        "MOYENNE.SI" => trf!("moyenne des cellules de {a} qui correspondent à {b}", a, b),
        "RECHERCHEV" => {
            let exact = matches!(
                args.get(3),
                Some(FormulaNode::Bool(false)) | Some(FormulaNode::Number(0.0))
            );
            let base = trf!(
                "recherche de {a} dans la première colonne de {b}, et valeur de la colonne {c}",
                a,
                b,
                c
            );
            if exact {
                trf!("{base} (correspondance exacte)", base)
            } else {
                base
            }
        }
        "INDEX" if has(2) => trf!("valeur de {a} à la ligne {b} et à la colonne {c}", a, b, c),
        // INDEX(…; EQUIV(x; plage; 0)) : « à la position de x dans la plage ».
        "INDEX" => match args.get(1) {
            Some(FormulaNode::Call {
                info: Some(i),
                args: inner,
                ..
            }) if i.fr == "EQUIV" && inner.len() >= 2 => trf!(
                "valeur de {a} à la position de {x} dans {r}",
                a,
                x = phrase(&inner[0]),
                r = phrase(&inner[1])
            ),
            _ => trf!("valeur de {a} à la position {b}", a, b),
        },
        "EQUIV" => trf!("position de {a} dans {b}", a, b),
        "CONCAT" | "CONCATENER" => trf!("{all} mis bout à bout", all),
        "GAUCHE" if has(1) => trf!("les {b} premiers caractères de {a}", a, b),
        "GAUCHE" => trf!("le premier caractère de {a}", a),
        "DROITE" if has(1) => trf!("les {b} derniers caractères de {a}", a, b),
        "DROITE" => trf!("le dernier caractère de {a}", a),
        "STXT" => trf!(
            "{c} caractères de {a}, à partir de la position {b}",
            a,
            b,
            c
        ),
        "NBCAR" => trf!("nombre de caractères de {a}", a),
        "MAJUSCULE" => trf!("{a} en majuscules", a),
        "MINUSCULE" => trf!("{a} en minuscules", a),
        "SUPPRESPACE" => trf!("{a} sans espaces superflus", a),
        "TEXTE" => trf!("{a} mis en forme selon {b}", a, b),
        "AUJOURDHUI" => tr("la date du jour").to_string(),
        "DATE" => trf!("la date de l'année {a}, mois {b}, jour {c}", a, b, c),
        "ANNEE" => trf!("l'année de {a}", a),
        "MOIS" => trf!("le mois de {a}", a),
        "JOUR" => trf!("le jour de {a}", a),
        "VPM" => trf!(
            "remboursement d'un emprunt de {c} au taux {a} sur {b} périodes",
            a,
            b,
            c
        ),
        "PI" => tr("le nombre π").to_string(),
        _ if args.is_empty() => format!("{name}()"),
        _ => trf!("{name} de {all}", name, all),
    }
}

/// Explication en clair d'une formule, phrase complète.
fn explain_formula(tree: &FormulaNode) -> String {
    let p = phrase(tree);
    let mut chars = p.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => p,
    }
}

/// Explication d'une erreur en mots simples.
fn error_text(c: &ErrorCause) -> String {
    match c {
        ErrorCause::Syntax(m) => trf!(
            "Formule incorrecte : {m}",
            m = varium_calc::message_in(crate::tr::lang(), m)
        ),
        ErrorCause::DivZero {
            cell: Some(cell),
            empty: true,
        } => trf!(
            "#DIV/0! : la formule divise par zéro, cellule {cell} vide",
            cell
        ),
        ErrorCause::DivZero {
            cell: Some(cell),
            empty: false,
        } => trf!("#DIV/0! : la formule divise par zéro ({cell} vaut 0)", cell),
        ErrorCause::DivZero { cell: None, .. } => {
            tr("#DIV/0! : la formule divise par zéro").to_string()
        }
        ErrorCause::EmptyAverage => tr("#DIV/0! : aucune valeur numérique à moyenner").to_string(),
        ErrorCause::Text {
            cell: Some(cell),
            text,
        } => trf!(
            "#VALEUR! : {cell} contient du texte (« {text} ») là où un nombre est attendu",
            cell,
            text
        ),
        ErrorCause::Text { cell: None, text } => {
            trf!("#VALEUR! : « {text} » est du texte, pas un nombre", text)
        }
        ErrorCause::BadRef => {
            tr("#REF! : la formule cite une cellule ou une feuille supprimée").to_string()
        }
        ErrorCause::UnknownName(n) if n.is_empty() => {
            tr("#NOM? : nom inconnu dans la formule").to_string()
        }
        ErrorCause::UnknownName(name) => {
            trf!("#NOM? : « {name} » n'est pas une fonction connue", name)
        }
        ErrorCause::Circular => {
            tr("#CIRC! : la formule dépend de sa propre valeur (référence circulaire)").to_string()
        }
        ErrorCause::NotFound(Some(value)) => trf!("#N/A : « {value} » est introuvable", value),
        ErrorCause::NotFound(None) => tr("#N/A : valeur introuvable").to_string(),
        ErrorCause::Num => {
            tr("#NOMBRE! : calcul impossible (racine d'un nombre négatif, nombre trop grand…)")
                .to_string()
        }
        ErrorCause::FromCell { cell, error } => trf!(
            "{code} : l'erreur vient de la cellule {cell}",
            code = error.code(),
            cell
        ),
        ErrorCause::Other(e) => match e {
            CalcError::Div0 => tr("#DIV/0! : division par zéro").to_string(),
            CalcError::Value => tr("#VALEUR! : type de valeur incorrect").to_string(),
            CalcError::Ref => tr("#REF! : référence invalide").to_string(),
            CalcError::Name => tr("#NOM? : nom inconnu dans la formule").to_string(),
            CalcError::Circular => {
                tr("#CIRC! : la formule dépend de sa propre valeur (référence circulaire)")
                    .to_string()
            }
            CalcError::NA => tr("#N/A : valeur non disponible").to_string(),
            CalcError::Num => tr("#NOMBRE! : nombre invalide ou hors limites").to_string(),
        },
    }
}

/// Le graphique qui convient à la forme des données.
fn recommend_chart(shape: &varium_calc::DataShape, d: &ChartData) -> ChartKind {
    let n = d.labels.len();
    let series = d.series.len();
    let all_positive = d.series.iter().all(|(_, v)| v.iter().all(|x| *x >= 0.0));
    if series == 1 && shape.label_col && (2..=6).contains(&n) && all_positive && !shape.temporal {
        ChartKind::Secteurs
    } else if shape.temporal || n > 12 {
        ChartKind::Courbes
    } else if series >= 2 && !shape.label_col && !shape.header {
        ChartKind::Nuage
    } else if d.labels.iter().any(|l| l.chars().count() > 14) {
        ChartKind::BarresH
    } else {
        ChartKind::Barres
    }
}

/// Tous les choix de chaque onglet de l'analyse rapide.
fn qa_choices(tab: usize, recommended: ChartKind) -> Vec<(QaChoice, &'static str)> {
    match tab {
        0 => vec![
            (
                QaChoice::Format(QuickFormat::DataBars),
                n_("Barres de données"),
            ),
            (
                QaChoice::Format(QuickFormat::ColorScale),
                n_("Échelle de couleurs"),
            ),
            (
                QaChoice::Format(QuickFormat::Duplicates),
                n_("Valeurs en double"),
            ),
            (QaChoice::Format(QuickFormat::Top10), n_("10 premiers")),
            (
                QaChoice::Format(QuickFormat::Clear),
                n_("Effacer la mise en forme"),
            ),
        ],
        1 => {
            let mut v = vec![(QaChoice::Chart(recommended), n_("Recommandé"))];
            for k in [
                ChartKind::Barres,
                ChartKind::Courbes,
                ChartKind::Secteurs,
                ChartKind::BarresH,
                ChartKind::Nuage,
            ] {
                if k != recommended {
                    v.push((QaChoice::Chart(k), ""));
                }
            }
            v
        }
        2 => vec![
            (
                QaChoice::Total(QuickTotal::SumBelow),
                n_("Somme (ligne dessous)"),
            ),
            (
                QaChoice::Total(QuickTotal::SumRight),
                n_("Somme (colonne à droite)"),
            ),
            (QaChoice::Total(QuickTotal::AverageBelow), n_("Moyenne")),
            (QaChoice::Total(QuickTotal::CountBelow), n_("Nombre")),
            (
                QaChoice::Total(QuickTotal::PercentOfTotal),
                n_("% du total"),
            ),
        ],
        _ => vec![(QaChoice::Table, n_("Mettre sous forme de tableau"))],
    }
}

impl CalcApp {
    // ---------------- Saisie dans la cellule ----------------

    /// L'éditeur posé sur la cellule active : saisie semi-automatique (suffixe
    /// en gris, Tab ou Entrée l'accepte), fonctions proposées après `=` et
    /// syntaxe de la fonction en cours.
    fn cell_editor(&mut self, ui: &mut egui::Ui, ar: Rect) {
        use egui::Modifiers as M;
        let Some(now_text) = self.edit.clone() else {
            return;
        };
        let id = egui::Id::unique("calc-cell-edit");
        let w = ar.width().max(160.0);
        let er = Rect::from_min_size(ar.min, Vec2::new(w, ar.height().max(ROW_H)));

        // Fonctions dont le nom commence par ce qui est tapé.
        let ident = trailing_ident(&now_text).map(str::to_string);
        let matches = match &ident {
            Some(i) if self.fx_popup.dismissed.as_deref() != Some(now_text.as_str()) => {
                function_matches(i)
            }
            _ => Vec::new(),
        };
        let mut insert_fn: Option<&'static FunctionInfo> = None;
        if matches.is_empty() {
            self.fx_popup.selected = 0;
        } else {
            let n = matches.len();
            let long = ident.as_ref().is_some_and(|i| i.chars().count() >= 2);
            let (down, up, tab, enter, esc) = ui.input_mut(|i| {
                (
                    i.consume_key(M::NONE, Key::ArrowDown),
                    i.consume_key(M::NONE, Key::ArrowUp),
                    i.consume_key(M::NONE, Key::Tab),
                    long && i.consume_key(M::NONE, Key::Enter),
                    i.consume_key(M::NONE, Key::Escape),
                )
            });
            let mut sel = self.fx_popup.selected.min(n - 1);
            if down {
                sel = (sel + 1) % n;
            }
            if up {
                sel = (sel + n - 1) % n;
            }
            self.fx_popup.selected = sel;
            if tab || enter {
                insert_fn = Some(matches[sel]);
            }
            if esc {
                self.fx_popup.dismissed = Some(now_text.clone());
            }
        }
        if let (Some(f), Some(i)) = (insert_fn, &ident)
            && let Some(t) = &mut self.edit
        {
            let keep = t.len() - i.len();
            t.truncate(keep);
            t.push_str(f.fr);
            t.push('(');
            self.focus_edit = true;
            self.fx_popup.selected = 0;
        }

        let Some(text) = &mut self.edit else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(er));
        let out = egui::TextEdit::singleline(text)
            .id(id)
            .margin(Vec2::new(3.0, 3.0))
            .font(egui::TextStyle::Body)
            .desired_width(er.width() - 6.0)
            // Tab est géré ici (fonction proposée, ou cellule suivante) : egui
            // ne doit pas confier le focus au bouton suivant de l'interface,
            // sinon la frappe suivante se perd.
            .event_filter(egui::EventFilter {
                tab: true,
                escape: !matches.is_empty(),
                horizontal_arrows: true,
                vertical_arrows: true,
            })
            .show(&mut child);
        let r = out.response;
        let current = text.clone();
        // Saisie semi-automatique d'après les valeurs de la colonne (pas
        // après un effacement).
        if current.len() < self.ac_prev_len || current.starts_with('=') || current.trim().is_empty()
        {
            self.completion = None;
        } else if current.len() > self.ac_prev_len {
            self.completion = self.column_completion(&current);
        }
        self.ac_prev_len = current.len();
        if current != now_text {
            // La liste des fonctions suit la frappe dès l'image suivante.
            ui.ctx().request_repaint();
        }
        if let Some(c) = &self.completion {
            let text = &current;
            let typed = text.chars().count();
            let suffix: String = c.chars().skip(typed).collect();
            let fits = c
                .chars()
                .take(typed)
                .flat_map(char::to_lowercase)
                .eq(text.chars().flat_map(char::to_lowercase));
            if fits && !suffix.is_empty() {
                let font = egui::TextStyle::Body.resolve(ui.style());
                let galley =
                    ui.painter()
                        .layout_no_wrap(suffix, font, ui.visuals().weak_text_color());
                let pos = out.galley_pos + Vec2::new(out.galley.size().x, 0.0);
                let sel_bg = ui.visuals().selection.bg_fill.gamma_multiply(0.35);
                let rect = Rect::from_min_size(pos, galley.size());
                ui.painter().rect_filled(rect, 1.0, sel_bg);
                ui.painter().galley(pos, galley, Color32::GRAY);
            }
        }
        if self.focus_edit {
            r.request_focus();
            self.focus_edit = false;
            // curseur à la fin
            if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), id) {
                let end = egui::text::CCursor::new(egui::text::CharIndex(current.chars().count()));
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::one(end)));
                st.store(ui.ctx(), id);
            }
        }

        // Liste des fonctions, ou syntaxe de la fonction en cours.
        let below = er.left_bottom() + Vec2::new(0.0, 2.0);
        if !matches.is_empty() {
            let sel = self.fx_popup.selected.min(matches.len() - 1);
            egui::Area::new(egui::Id::unique("calc-fx-popup"))
                .order(egui::Order::Tooltip)
                .fixed_pos(below)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(360.0);
                        for (i, f) in matches.iter().enumerate() {
                            let t = RichText::new(f.fr).monospace();
                            let _ = ui
                                .selectable_label(i == sel, if i == sel { t.strong() } else { t });
                        }
                        ui.separator();
                        let f = matches[sel];
                        ui.label(RichText::new(f.syntax).monospace());
                        ui.label(RichText::new(f.description).small());
                        ui.label(
                            RichText::new(tr(
                                "↑ ↓ pour choisir, Tab pour insérer, Échap pour fermer",
                            ))
                            .small()
                            .weak(),
                        );
                    });
                });
        } else if let Some((f, k)) = open_call(&current) {
            egui::Area::new(egui::Id::unique("calc-fx-hint"))
                .order(egui::Order::Tooltip)
                .fixed_pos(below)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(380.0);
                        ui.label(syntax_job(ui, f, k));
                        ui.label(RichText::new(f.description).small().weak());
                    });
                });
        }

        // Tab (sans fonction à insérer) quitte la cellule comme dans Calc.
        let tab_quitte = matches.is_empty()
            && r.has_focus()
            && ui.input(|i| {
                i.key_pressed(Key::Tab) && (i.modifiers.is_none() || i.modifiers.shift_only())
            });
        if tab_quitte {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        if r.lost_focus() || tab_quitte {
            let (enter, tab, esc, shift) = ui.input(|i| {
                (
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Tab),
                    i.key_pressed(Key::Escape),
                    i.modifiers.shift,
                )
            });
            if esc {
                self.edit = None;
                self.completion = None;
            } else {
                // Entrée ou Tab acceptent la valeur proposée.
                if (enter || tab)
                    && let Some(c) = self.completion.take()
                    && let Some(t) = &mut self.edit
                    && c.chars().count() > t.chars().count()
                {
                    *t = c;
                }
                self.completion = None;
                self.commit();
                if enter {
                    self.move_by(if shift { -1 } else { 1 }, 0, false);
                } else if tab {
                    self.move_by(0, if shift { -1 } else { 1 }, false);
                }
            }
            self.ac_prev_len = 0;
        }
    }

    /// Valeur de la colonne active qui complète le texte tapé.
    fn column_completion(&self, typed: &str) -> Option<String> {
        let sheet = self.wb.sheets.get(self.sheet)?;
        let col = self.cur.col;
        let values: Vec<String> = sheet
            .cells()
            .filter(|(c, cell)| c.col == col && c.row != self.cur.row && !cell.input.is_empty())
            .take(20_000)
            .filter_map(|(c, _)| match self.wb.value(self.sheet, c) {
                Value::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        varium_calc::autocomplete(values.iter().map(String::as_str), typed)
    }

    // ---------------- Remplissage instantané ----------------

    /// Cherche un remplissage instantané pour la colonne de la cellule active.
    /// `auto` : proposé de lui-même après une saisie (il faut alors au moins
    /// deux exemples et une vraie transformation). Renvoie `true` s'il y en a un.
    fn suggest_flash(&mut self, auto: bool) -> bool {
        let sheet = self.sheet;
        let target = self.cur.col;
        let row0 = self.cur.row;
        let wb = &self.wb;
        let filled = |r: u32, c: u32| !wb.input(sheet, CellRef::new(r, c)).is_empty();
        let (used_r, _) = wb.used_size(sheet);
        let lo = row0.saturating_sub(2000);
        let hi = (row0 + 2000).min(used_r.max(row0 + 1));
        let col_used = |c: u32| (lo..=hi).any(|r| filled(r, c));
        // Colonnes sources : les colonnes remplies voisines.
        let mut cols = Vec::new();
        let mut c = target;
        while c > 0 && cols.len() < 6 && col_used(c - 1) {
            c -= 1;
            cols.push(c);
        }
        cols.reverse();
        let mut c = target + 1;
        while c < varium_calc::MAX_COLS && cols.len() < 8 && col_used(c) {
            cols.push(c);
            c += 1;
        }
        if cols.is_empty() {
            return false;
        }
        let any_src = |r: u32| cols.iter().any(|&c| filled(r, c));
        // Lignes : le bloc de lignes remplies autour de la cellule active.
        let mut top = row0;
        while top > 0 && any_src(top - 1) {
            top -= 1;
        }
        let mut bottom = row0;
        while bottom + 1 < varium_calc::MAX_ROWS && bottom < row0 + 100_000 && any_src(bottom + 1) {
            bottom += 1;
        }
        let row_values = |r: u32| -> Vec<String> {
            cols.iter()
                .map(|&c| wb.display(sheet, CellRef::new(r, c)))
                .collect()
        };
        let mut examples = Vec::new();
        let mut todo = Vec::new();
        for r in top..=bottom {
            let out = wb.display(sheet, CellRef::new(r, target));
            if out.is_empty() {
                if any_src(r) {
                    todo.push(r);
                }
            } else if any_src(r) && examples.len() < 6 {
                examples.push((r, row_values(r), out));
            }
        }
        if examples.is_empty() || todo.is_empty() || (auto && examples.len() < 2) {
            return false;
        }
        let as_pairs = |ex: &[(u32, Vec<String>, String)]| -> Vec<(Vec<String>, String)> {
            ex.iter().map(|(_, r, o)| (r.clone(), o.clone())).collect()
        };
        let mut program = varium_calc::FlashProgram::infer(&as_pairs(&examples));
        // La première ligne est peut-être un en-tête (« Prénom ») : on réessaie sans.
        if program.is_none() && examples.len() > 1 && examples[0].0 == top {
            program = varium_calc::FlashProgram::infer(&as_pairs(&examples[1..]));
            todo.retain(|&r| r != top);
        }
        let Some(program) = program else {
            if !auto {
                self.toast = Some((
                    tr("Remplissage instantané : aucune règle trouvée. Tapez un ou deux exemples de plus.")
                        .to_string(),
                    self.now,
                    true,
                ));
            }
            return false;
        };
        if auto && (program.is_constant() || program.is_plain_copy()) {
            return false;
        }
        let cells: BTreeMap<CellRef, String> = todo
            .into_iter()
            .filter_map(|r| {
                let v = program.apply(&row_values(r))?;
                (!v.is_empty()).then(|| (CellRef::new(r, target), v))
            })
            .collect();
        if cells.is_empty() {
            return false;
        }
        self.flash = Some(FlashPreview { sheet, cells });
        true
    }

    fn accept_flash(&mut self) {
        let Some(f) = self.flash.take() else { return };
        if f.sheet != self.sheet {
            return;
        }
        self.snapshot();
        let n = f.cells.len();
        for (at, v) in f.cells {
            // Gardé tel quel : « 06 12 34 56 78 » ou « 00123 » restent du texte.
            let input = if v.starts_with('=') || v.starts_with('\'') {
                format!("'{v}")
            } else {
                v
            };
            self.wb.set_input(self.sheet, at, &input);
        }
        self.toast = Some((
            trf!("Remplissage instantané : {n} cellules remplies", n),
            self.now,
            false,
        ));
    }

    // ---------------- Collage ----------------

    /// Colle un texte du presse-papiers : la copie interne s'il vient de Varium
    /// (formules et formats), sinon un tableau découpé et converti.
    fn paste_text(&mut self, ctx: &egui::Context, text: &str, special: bool) {
        let internal = self.clip.as_ref().filter(|c| c.matches_text(text)).cloned();
        let external = internal.is_none();
        let clip = internal.unwrap_or_else(|| Clip::from_external(text));
        if clip.is_empty() {
            return;
        }
        if special {
            self.paste_dialog = Some(PasteDialog {
                clip,
                opts: PasteOptions::default(),
                external,
            });
            return;
        }
        self.snapshot();
        self.wb.paste(self.sheet, self.cur, &clip);
        self.select_pasted(&clip, false);
        if external && (clip.rows > 1 || clip.cols > 1) {
            let (src, _) = varium_calc::parse_table(text);
            let kind = match src {
                varium_calc::PasteSource::Html => tr("tableau HTML"),
                varium_calc::PasteSource::Markdown => tr("tableau Markdown"),
                varium_calc::PasteSource::Tabs => tr("tabulations"),
                varium_calc::PasteSource::Delimited(';') => tr("points-virgules"),
                varium_calc::PasteSource::Delimited(_) => tr("virgules (CSV)"),
                varium_calc::PasteSource::Lines => tr("une valeur par ligne"),
            };
            self.notify(
                ctx,
                trf!(
                    "Collé : {rows} lignes × {cols} colonnes ({kind})",
                    rows = clip.rows,
                    cols = clip.cols,
                    kind
                ),
                false,
            );
        }
        // Après l'annonce du collage : celle des totaux prolongés passe devant.
        self.suivre_totaux(self.selection());
    }

    /// Sélectionne la zone qui vient d'être collée.
    fn select_pasted(&mut self, clip: &Clip, transpose: bool) {
        let (rows, cols) = if transpose {
            (clip.cols, clip.rows)
        } else {
            (clip.rows, clip.cols)
        };
        self.anchor = self.cur;
        self.cur = self
            .anchor
            .offset(i64::from(rows) - 1, i64::from(cols) - 1)
            .unwrap_or(self.anchor);
        std::mem::swap(&mut self.anchor, &mut self.cur);
    }

    /// Demande le texte du presse-papiers du système (il arrive à l'image
    /// suivante, par un événement de collage).
    fn request_paste(&mut self, ctx: &egui::Context, special: bool) {
        self.paste_request = Some((special, ctx.input(|i| i.time)));
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }

    fn paste_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.paste_dialog.take() else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        crate::tactile::fenetre(egui::Window::new(tr("Collage spécial")), ctx)
            .id(egui::Id::unique("calc-paste-special"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(trf!(
                        "{rows} lignes × {cols} colonnes, collées à partir de {cell}",
                        rows = dlg.clip.rows,
                        cols = dlg.clip.cols,
                        cell = self.cur.name()
                    ))
                    .weak(),
                );
                if dlg.external {
                    ui.label(
                        RichText::new(tr("Texte venu d'une autre application"))
                            .small()
                            .weak(),
                    );
                }
                ui.add_space(4.0);
                for (what, label) in [
                    (PasteWhat::All, tr("Tout (contenu et mise en forme)")),
                    (
                        PasteWhat::Values,
                        tr("Valeurs seules (résultats des formules)"),
                    ),
                    (PasteWhat::Formulas, tr("Formules, sans la mise en forme")),
                    (PasteWhat::Formats, tr("Mise en forme seule")),
                ] {
                    ui.radio_value(&mut dlg.opts.what, what, label);
                }
                ui.separator();
                ui.checkbox(
                    &mut dlg.opts.transpose,
                    tr("Transposer (lignes ↔ colonnes)"),
                );
                ui.checkbox(&mut dlg.opts.skip_blanks, tr("Ignorer les cellules vides"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr("Coller")).clicked() {
                        apply = true;
                    }
                    if ui.button(tr("Annuler")).clicked() {
                        dlg.clip = Clip::default();
                    }
                });
            });
        if apply {
            self.snapshot();
            self.wb
                .paste_special(self.sheet, self.cur, &dlg.clip, dlg.opts);
            let transpose = dlg.opts.transpose;
            let clip = dlg.clip.clone();
            self.select_pasted(&clip, transpose);
            self.suivre_totaux(self.selection());
            return;
        }
        if open && !dlg.clip.is_empty() {
            self.paste_dialog = Some(dlg);
        }
    }

    // ---------------- Analyse rapide ----------------

    fn open_quick_analysis(&mut self, ctx: &egui::Context, anchor: Option<Pos2>) {
        let range = self.selection();
        let anchor = anchor.unwrap_or_else(|| ctx.content_rect().center());
        self.qa = Some(QuickAnalysisState {
            range,
            sheet: self.sheet,
            tab: 0,
            anchor,
            opened_at: ctx.input(|i| i.time),
        });
        self.qa_preview = None;
    }

    /// Applique un choix de l'analyse rapide au classeur donné.
    fn apply_qa(wb: &mut Workbook, sheet: usize, range: Range, c: QaChoice) {
        match c {
            QaChoice::Format(f) => wb.quick_format(sheet, range, f),
            QaChoice::Total(t) => {
                let label = match t {
                    QuickTotal::AverageBelow => tr("Moyenne"),
                    QuickTotal::CountBelow => tr("Nombre"),
                    QuickTotal::PercentOfTotal => tr("% du total"),
                    _ => tr("Total"),
                };
                wb.quick_total(sheet, range, t, label);
            }
            QaChoice::Table => {
                wb.format_as_table(sheet, range);
            }
            QaChoice::Chart(_) => {}
        }
    }

    fn quick_analysis_ui(&mut self, ctx: &egui::Context) {
        let Some(qa) = &self.qa else {
            self.qa_preview = None;
            return;
        };
        if qa.sheet != self.sheet {
            self.qa = None;
            return;
        }
        let (range, sheet, mut tab, anchor, opened_at) =
            (qa.range, qa.sheet, qa.tab, qa.anchor, qa.opened_at);
        let shape = self.wb.data_shape(sheet, range);
        let data = chart_data(&self.wb, sheet, range);
        let recommended = recommend_chart(&shape, &data);
        let mut hovered: Option<QaChoice> = None;
        let mut chosen: Option<QaChoice> = None;
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("calc-quick-analysis"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor + Vec2::new(4.0, 4.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.horizontal(|ui| {
                        ui.strong(tr("Analyse rapide"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("✕").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        for (i, t) in [
                            tr("Mise en forme"),
                            tr("Graphiques"),
                            tr("Totaux"),
                            tr("Tableau"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            ui.selectable_value(&mut tab, i, t);
                        }
                    });
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        for (choice, label) in qa_choices(tab, recommended) {
                            let text = match choice {
                                QaChoice::Chart(k) if label.is_empty() => k.label().to_string(),
                                QaChoice::Chart(k) => format!("★ {} ({})", tr(label), k.label()),
                                _ => tr(label).to_string(),
                            };
                            let disabled = matches!(choice, QaChoice::Total(_) | QaChoice::Chart(_))
                                && shape.numeric_cols.is_empty();
                            let r = ui.add_enabled(!disabled, egui::Button::new(text));
                            if r.hovered() {
                                hovered = Some(choice);
                            }
                            if r.clicked() {
                                chosen = Some(choice);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    let chart = match hovered {
                        Some(QaChoice::Chart(k)) => Some(k),
                        _ if tab == 1 => Some(recommended),
                        _ => None,
                    };
                    if let Some(k) = chart {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(320.0, 170.0), Sense::hover());
                        draw_chart(ui, r, k, &data);
                    } else {
                        ui.label(
                            RichText::new(tr("Survolez un choix pour l'aperçu dans la feuille ; cliquez pour l'appliquer."))
                                .small()
                                .weak(),
                        );
                    }
                });
            });
        if let Some(q) = &mut self.qa {
            q.tab = tab;
        }
        // Un clic ailleurs ferme le menu.
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.pointer.any_pressed())
            && now - opened_at > 0.2
            && !ctx
                .pointer_interact_pos()
                .is_some_and(|p| area.response.rect.contains(p))
        {
            close = true;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        // Aperçu en direct dans la grille.
        match hovered {
            Some(c) if !matches!(c, QaChoice::Chart(_)) => {
                if self.qa_preview.as_ref().map(|(k, _)| *k) != Some(c) {
                    let mut w = self.wb.clone();
                    Self::apply_qa(&mut w, sheet, range, c);
                    self.qa_preview = Some((c, w));
                }
            }
            _ => self.qa_preview = None,
        }
        if let Some(c) = chosen {
            match c {
                QaChoice::Chart(kind) => {
                    self.chart = Some(Chart { kind, sheet, range });
                }
                c => {
                    self.snapshot();
                    Self::apply_qa(&mut self.wb, sheet, range, c);
                }
            }
            close = true;
        }
        if close {
            self.qa = None;
            self.qa_preview = None;
        }
    }

    // ---------------- Filtres ----------------

    fn toggle_auto_filter(&mut self) {
        self.snapshot();
        let has = self
            .wb
            .sheets
            .get(self.sheet)
            .is_some_and(|s| s.auto_filter.is_some());
        if has {
            self.wb.set_auto_filter(self.sheet, None);
        } else {
            let r = self.selection();
            self.wb.set_auto_filter(self.sheet, Some(r));
        }
        self.filter_popup = None;
    }

    fn open_filter_popup(&mut self, ctx: &egui::Context, col: u32, pos: Pos2) {
        let Some(af) = self
            .wb
            .sheets
            .get(self.sheet)
            .and_then(|s| s.auto_filter.clone())
        else {
            return;
        };
        let current = af.column(col);
        let values = self
            .wb
            .filter_values(self.sheet, col)
            .into_iter()
            .take(5000)
            .map(|(v, n)| {
                let on = !current.hidden.contains(&v);
                (v, n, on)
            })
            .collect();
        let (kind, value, value2) = filter_kind(current.condition.as_ref());
        self.filter_popup = Some(FilterPopup {
            col,
            pos,
            search: String::new(),
            values,
            kind,
            value,
            value2,
            opened_at: ctx.input(|i| i.time),
        });
    }

    fn filter_popup_ui(&mut self, ctx: &egui::Context) {
        let Some(mut fp) = self.filter_popup.take() else {
            return;
        };
        enum Act {
            Apply,
            Clear,
            Sort(bool),
            Close,
        }
        let mut act = None;
        let area = egui::Area::new(egui::Id::unique("calc-filter-popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(fp.pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(250.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Trier de A à Z")).clicked() {
                            act = Some(Act::Sort(true));
                        }
                        if ui.button(tr("Trier de Z à A")).clicked() {
                            act = Some(Act::Sort(false));
                        }
                    });
                    ui.separator();
                    ui.add(
                        egui::TextEdit::singleline(&mut fp.search)
                            .hint_text(tr("Rechercher…"))
                            .desired_width(f32::INFINITY),
                    );
                    let q = varium_core::merge::normalize(&fp.search);
                    let visible =
                        |v: &str| q.is_empty() || varium_core::merge::normalize(v).contains(&q);
                    let mut all = fp
                        .values
                        .iter()
                        .filter(|(v, ..)| visible(v))
                        .all(|(.., on)| *on);
                    if ui
                        .checkbox(&mut all, RichText::new(tr("(Tout sélectionner)")).italics())
                        .changed()
                    {
                        for (v, _, on) in &mut fp.values {
                            if visible(v) {
                                *on = all;
                            }
                        }
                    }
                    egui::ScrollArea::vertical()
                        .max_height(200.0)
                        .id_salt("calc-filter-values")
                        .show(ui, |ui| {
                            for (v, n, on) in &mut fp.values {
                                if !visible(v) {
                                    continue;
                                }
                                let label = if v.is_empty() {
                                    tr("(vides)").to_string()
                                } else {
                                    v.clone()
                                };
                                ui.checkbox(on, format!("{label}  ({n})"));
                            }
                        });
                    if !q.is_empty() && ui.small_button(tr("Ne garder que les résultats")).clicked()
                    {
                        for (v, _, on) in &mut fp.values {
                            *on = visible(v);
                        }
                        act = Some(Act::Apply);
                    }
                    ui.separator();
                    egui::ComboBox::from_id_salt("calc-filter-kind")
                        .width(230.0)
                        .selected_text(tr(FILTER_KINDS[fp.kind.min(FILTER_KINDS.len() - 1)]))
                        .show_ui(ui, |ui| {
                            for (k, label) in FILTER_KINDS.iter().enumerate() {
                                ui.selectable_value(&mut fp.kind, k, tr(label));
                            }
                        });
                    if (1..=12).contains(&fp.kind) {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut fp.value)
                                    .desired_width(if fp.kind == 7 { 100.0 } else { 230.0 })
                                    .hint_text(if fp.kind == 12 { "10" } else { "" }),
                            );
                            if fp.kind == 7 {
                                ui.label(tr("et"));
                                ui.add(
                                    egui::TextEdit::singleline(&mut fp.value2).desired_width(100.0),
                                );
                            }
                        });
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr("OK")).clicked() {
                            act = Some(Act::Apply);
                        }
                        if ui.button(tr("Effacer le filtre")).clicked() {
                            act = Some(Act::Clear);
                        }
                        if ui.button(tr("Annuler")).clicked() {
                            act = Some(Act::Close);
                        }
                    });
                });
            });
        let now = ctx.input(|i| i.time);
        if act.is_none()
            && ((ctx.input(|i| i.pointer.any_pressed())
                && now - fp.opened_at > 0.2
                && !ctx
                    .pointer_interact_pos()
                    .is_some_and(|p| area.response.rect.contains(p))
                && !ctx.any_popup_open())
                || ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            act = Some(Act::Close);
        }
        match act {
            None => self.filter_popup = Some(fp),
            Some(Act::Close) => {}
            Some(Act::Apply) => {
                self.snapshot();
                let hidden = fp
                    .values
                    .iter()
                    .filter(|(.., on)| !*on)
                    .map(|(v, ..)| v.clone())
                    .collect();
                self.wb.set_column_filter(
                    self.sheet,
                    ColumnFilter {
                        col: fp.col,
                        hidden,
                        condition: filter_condition(fp.kind, &fp.value, &fp.value2),
                    },
                );
            }
            Some(Act::Clear) => {
                self.snapshot();
                self.wb.set_column_filter(
                    self.sheet,
                    ColumnFilter {
                        col: fp.col,
                        ..ColumnFilter::default()
                    },
                );
            }
            Some(Act::Sort(asc)) => {
                self.snapshot();
                self.wb.sort_filter(self.sheet, fp.col, asc);
            }
        }
    }

    // ---------------- Assistant de formule ----------------

    fn open_wizard(&mut self) {
        self.commit();
        let input = self.wb.input(self.sheet, self.cur).to_string();
        // Une formule « =FONCTION(a;b) » existante est reprise.
        let mut func = None;
        let mut args = Vec::new();
        if let Some(rest) = input.strip_prefix('=')
            && let Some(open) = rest.find('(')
            && rest.ends_with(')')
            && let Some(f) = varium_calc::function_info(rest[..open].trim())
        {
            func = Some(f);
            let inner = &rest[open + 1..rest.len() - 1];
            let mut depth = 0i32;
            let mut cur = String::new();
            let mut in_str = false;
            for c in inner.chars() {
                match c {
                    '"' => in_str = !in_str,
                    '(' if !in_str => depth += 1,
                    ')' if !in_str => depth -= 1,
                    ';' if !in_str && depth == 0 => {
                        args.push(std::mem::take(&mut cur).trim().to_string());
                        continue;
                    }
                    _ => {}
                }
                cur.push(c);
            }
            if !cur.trim().is_empty() || !args.is_empty() {
                args.push(cur.trim().to_string());
            }
        }
        self.wizard = Some(Wizard {
            sheet: self.sheet,
            target: self.cur,
            category: None,
            search: String::new(),
            func,
            args,
            active: None,
            last_sel: self.selection(),
        });
    }

    fn wizard_formula(w: &Wizard) -> Option<String> {
        let f = w.func?;
        let mut args: Vec<&str> = w.args.iter().map(|a| a.trim()).collect();
        while args.last().is_some_and(|a| a.is_empty()) {
            args.pop();
        }
        Some(format!("={}({})", f.fr, args.join(";")))
    }

    fn wizard_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.wizard.take() else {
            return;
        };
        // La sélection de la grille remplit l'argument actif.
        let sel = self.selection();
        if sel != w.last_sel {
            if let Some(i) = w.active
                && let Some(slot) = w.args.get_mut(i)
                && self.sheet == w.sheet
            {
                *slot = if sel.start == sel.end {
                    sel.start.name()
                } else {
                    sel.name()
                };
            }
            w.last_sel = sel;
        }
        let mut open = true;
        let mut insert = false;
        let mut cancel = false;
        crate::tactile::fenetre(egui::Window::new(tr("Assistant de formule")), ctx)
            .id(egui::Id::unique("calc-formula-wizard"))
            .open(&mut open)
            .default_width(560.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(trf!("Formule pour la cellule {cell}", cell = w.target.name())).weak());
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("calc-wizard-cat")
                        .width(160.0)
                        .selected_text(w.category.map_or(tr("Toutes les catégories"), category_label))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut w.category, None, tr("Toutes les catégories"));
                            for c in FunctionCategory::ALL {
                                ui.selectable_value(&mut w.category, Some(c), category_label(c));
                            }
                        });
                    ui.add(
                        egui::TextEdit::singleline(&mut w.search)
                            .hint_text(tr("Chercher : somme, date, texte…"))
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.columns(2, |cols| {
                    let q = varium_core::merge::normalize(&w.search);
                    egui::ScrollArea::vertical()
                        .id_salt("calc-wizard-list")
                        .max_height(260.0)
                        .show(&mut cols[0], |ui| {
                            for f in varium_calc::functions() {
                                if w.category.is_some_and(|c| f.category() != c) {
                                    continue;
                                }
                                let hay = varium_core::merge::normalize(&format!(
                                    "{} {} {}",
                                    f.fr, f.en, f.description
                                ));
                                if !q.is_empty() && !hay.contains(&q) {
                                    continue;
                                }
                                let on = w.func.is_some_and(|g| g.fr == f.fr);
                                if ui
                                    .selectable_label(on, RichText::new(f.fr).monospace())
                                    .on_hover_text(f.description)
                                    .clicked()
                                    && !on
                                {
                                    w.func = Some(f);
                                    w.args.clear();
                                    w.active = Some(0);
                                }
                            }
                        });
                    let ui = &mut cols[1];
                    let Some(f) = w.func else {
                        ui.label(RichText::new(tr("Choisissez une fonction dans la liste.")).italics());
                        return;
                    };
                    let names = f.arguments();
                    let variadic = names.last() == Some(&"…");
                    let fixed: Vec<&str> = names.iter().copied().filter(|a| *a != "…").collect();
                    let wanted = if variadic {
                        (w.args.iter().rposition(|a| !a.trim().is_empty()).map_or(0, |i| i + 1) + 1)
                            .max(fixed.len())
                            .min(30)
                    } else {
                        fixed.len()
                    };
                    w.args.resize(wanted.max(w.args.len().min(wanted)), String::new());
                    ui.label(RichText::new(f.syntax).monospace().strong());
                    ui.label(RichText::new(f.description).small());
                    ui.add_space(4.0);
                    egui::Grid::new("calc-wizard-args")
                        .num_columns(3)
                        .spacing([6.0, 4.0])
                        .show(ui, |ui| {
                            for i in 0..w.args.len() {
                                let name = fixed.get(i).map_or_else(
                                    || {
                                        let base = fixed.last().copied().unwrap_or("valeur");
                                        let stem = base.trim_end_matches(|c: char| c.is_ascii_digit());
                                        format!("{stem}{}", i + 1)
                                    },
                                    |s| s.to_string(),
                                );
                                ui.label(RichText::new(name).monospace());
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut w.args[i])
                                        .desired_width(150.0)
                                        .font(egui::TextStyle::Monospace),
                                );
                                if r.gained_focus() || r.clicked() {
                                    w.active = Some(i);
                                }
                                let on = w.active == Some(i);
                                if ui
                                    .selectable_label(on, "⊞")
                                    .on_hover_text(tr("Sélectionner sur la feuille : cliquez ou faites glisser dans la grille"))
                                    .clicked()
                                {
                                    w.active = if on { None } else { Some(i) };
                                }
                                ui.end_row();
                            }
                        });
                });
                ui.separator();
                if let Some(formula) = Self::wizard_formula(&w) {
                    ui.label(RichText::new(&formula).monospace());
                    let v = self.wb.evaluate(w.sheet, w.target, &formula);
                    match &v {
                        Value::Error(_) => {
                            let why = self
                                .wb
                                .formula_error_cause(w.sheet, w.target, &formula)
                                .map(|c| error_text(&c))
                                .unwrap_or_default();
                            ui.colored_label(Color32::from_rgb(0xD0, 0x30, 0x2A), why);
                        }
                        v => {
                            let fmt = self.wb.format(w.sheet, w.target).number;
                            ui.label(trf!(
                                "Résultat : {v}",
                                v = varium_calc::format_value(v, fmt)
                            ));
                        }
                    }
                    if let Some(tree) = self.wb.formula_tree(w.sheet, &formula) {
                        ui.label(RichText::new(explain_formula(&tree)).italics().weak());
                    }
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(w.func.is_some(), egui::Button::new(tr("Insérer")))
                        .clicked()
                    {
                        insert = true;
                    }
                    if ui.button(tr("Annuler")).clicked() {
                        cancel = true;
                    }
                });
            });
        if insert && let Some(formula) = Self::wizard_formula(&w) {
            self.snapshot();
            self.wb.set_input(w.sheet, w.target, &formula);
            self.sheet = w.sheet;
            self.cur = w.target;
            self.anchor = w.target;
            return;
        }
        if open && !cancel {
            self.wizard = Some(w);
        }
    }
}

// ---------------------------------------------------------------- Poser une question

/// Boîte « Poser une question » : une phrase simple devient des formules.
struct QuestionDialog {
    text: String,
    focus: bool,
    /// Dernier aperçu, avec ce qui l'a produit (texte, feuille, cellule).
    cache: Option<(
        String,
        usize,
        CellRef,
        Result<QuestionPreview, QuestionError>,
    )>,
}

/// Réponse prête à insérer, avec l'aperçu des cellules écrites.
struct QuestionPreview {
    answer: Answer,
    target: CellRef,
    /// Valeurs affichées, ligne par ligne.
    shown: Vec<Vec<String>>,
    grouped: bool,
}

fn operation_label(op: Operation) -> String {
    match op {
        Operation::Sum => tr("Total").to_string(),
        Operation::Average => tr("Moyenne").to_string(),
        Operation::Count => tr("Nombre").to_string(),
        Operation::Max => tr("Maximum").to_string(),
        Operation::Min => tr("Minimum").to_string(),
        Operation::Median => tr("Médiane").to_string(),
    }
}

fn question_error_text(e: &QuestionError) -> String {
    match e {
        QuestionError::Empty => {
            tr("Écrivez une question, par exemple « total des ventes par région ».").to_string()
        }
        QuestionError::NoData => tr("La feuille ne contient pas encore de données à interroger.").to_string(),
        QuestionError::NoOperation => tr(
            "Je n'ai pas compris ce qu'il faut calculer. Essayez « total », « moyenne », « maximum », « minimum », « médiane » ou « combien ».",
        ).to_string(),
        QuestionError::NoColumn { columns } => trf!(
            "Je n'ai pas trouvé la colonne. Colonnes disponibles : {liste}.",
            liste = columns.join(", ")
        ),
        QuestionError::GroupedUnsupported => {
            tr("Par groupe, je sais calculer le total, la moyenne et le nombre.").to_string()
        }
        QuestionError::TooManyGroups => {
            tr("Trop de valeurs différentes pour un regroupement lisible.").to_string()
        }
        QuestionError::NoDateColumn => tr(
            "Pour un total par mois, trimestre, semaine ou année, il faut une colonne de dates.",
        )
        .to_string(),
    }
}

impl CalcApp {
    fn open_question(&mut self) {
        self.commit();
        self.question = Some(QuestionDialog {
            text: String::new(),
            focus: true,
            cache: None,
        });
    }

    /// Traduit la question et prépare l'aperçu sur une copie du classeur.
    fn question_preview(&self, text: &str) -> Result<QuestionPreview, QuestionError> {
        let answer = self.wb.ask_in(self.sheet, text, crate::tr::lang())?;
        let (op, total) = (operation_label(answer.operation), tr("Total"));
        let cells = answer.cells(&op, total);
        let rows = cells.len() as u32;
        let cols = cells.iter().map(Vec::len).max().unwrap_or(0) as u32;
        let target = self.wb.free_spot(self.sheet, self.cur, rows, cols);
        let mut copy = self.wb.clone();
        let (rows, cols) = copy.apply_answer(self.sheet, target, &answer, &op, total);
        let shown = (0..rows)
            .map(|r| {
                (0..cols)
                    .map(|c| copy.display(self.sheet, CellRef::new(target.row + r, target.col + c)))
                    .collect()
            })
            .collect();
        Ok(QuestionPreview {
            grouped: answer.formula.is_none(),
            answer,
            target,
            shown,
        })
    }

    fn question_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.question.take() else {
            return;
        };
        let key = (d.text.clone(), self.sheet, self.cur);
        if d.cache
            .as_ref()
            .is_none_or(|(t, s, c, _)| (t, *s, *c) != (&key.0, key.1, key.2))
        {
            let r = self.question_preview(&d.text);
            d.cache = Some((key.0, key.1, key.2, r));
        }
        let mut open = true;
        let mut insert = false;
        let mut with_chart = false;
        let frequent: Vec<String> = self.recent_questions().into_iter().take(8).collect();
        crate::tactile::fenetre(egui::Window::new(tr("Poser une question")), ctx)
            .id(egui::Id::unique("calc-question"))
            .open(&mut open)
            .default_width(460.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Écrivez votre question en langage simple : Varium la traduit en formules.",
                ));
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut d.text)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Ex. : total des ventes par région")),
                );
                if d.focus {
                    resp.request_focus();
                    d.focus = false;
                }
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.label(
                    RichText::new(tr(
                        "Exemples : « moyenne de B », « combien de clients », « maximum des ventes », « total des ventes par région ».",
                    ))
                    .weak(),
                );
                ui.label(
                    RichText::new(tr(
                        "Avec des dates : « total par mois », « ventes par trimestre », « évolution des ventes », « ventes 2025 vs 2026 », « top 5 des produits ».",
                    ))
                    .weak(),
                );
                if !frequent.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr("Questions fréquentes :")).strong());
                        for q in &frequent {
                            if ui.small_button(q).clicked() {
                                d.text.clone_from(q);
                                d.focus = true;
                            }
                        }
                    });
                }
                ui.separator();
                match d.cache.as_ref().map(|c| &c.3) {
                    Some(Ok(p)) => {
                        ui.label(trf!(
                            "Résultat, écrit à partir de la cellule {cellule} :",
                            cellule = p.target.name()
                        ));
                        egui::Grid::new("calc-question-preview")
                            .striped(true)
                            .show(ui, |ui| {
                                for (i, row) in p.shown.iter().enumerate() {
                                    for cell in row {
                                        let t = RichText::new(cell);
                                        ui.label(if p.grouped && i == 0 { t.strong() } else { t });
                                    }
                                    ui.end_row();
                                }
                            });
                        ui.horizontal(|ui| {
                            if ui.button(tr("Insérer")).clicked() || enter {
                                insert = true;
                            }
                            if p.answer.chart_range(p.target).is_some()
                                && ui
                                    .button(tr("📊 Insérer avec un graphique"))
                                    .clicked()
                            {
                                insert = true;
                                with_chart = true;
                            }
                        });
                    }
                    Some(Err(e)) if !d.text.trim().is_empty() => {
                        ui.colored_label(Color32::from_rgb(0xD0, 0x30, 0x2A), question_error_text(e));
                    }
                    _ => {}
                }
            });
        if insert && let Some((_, _, _, Ok(p))) = d.cache.take() {
            self.remember_question(&d.text);
            self.snapshot();
            let (op, total) = (operation_label(p.answer.operation), tr("Total"));
            let (rows, cols) = self
                .wb
                .apply_answer(self.sheet, p.target, &p.answer, &op, total);
            self.cur = p.target;
            self.anchor = CellRef::new(
                (p.target.row + rows - 1).min(varium_calc::MAX_ROWS - 1),
                (p.target.col + cols - 1).min(varium_calc::MAX_COLS - 1),
            );
            if with_chart && let Some(range) = p.answer.chart_range(p.target) {
                self.chart = Some(Chart {
                    kind: if p.answer.period.is_some() {
                        ChartKind::Courbes
                    } else {
                        ChartKind::Barres
                    },
                    sheet: self.sheet,
                    range,
                });
            }
            return;
        }
        if open {
            self.question = Some(d);
        }
    }
}

// ---------------------------------------------------------------- Relire le classeur

/// « Le classeur se relit tout seul » : la relecture refaite discrètement après
/// chaque modification (une fois la saisie calmée), dont le résultat s'affiche en
/// pastille dans la barre d'état et en soulignement ondulé dans la grille.
#[derive(Default)]
struct RelectureDiscrete {
    /// Réglage (Affichage → Le classeur se relit tout seul), activé par défaut.
    active: bool,
    /// Génération du classeur relue (voir `Workbook::generation`) ; 0 : jamais.
    relue: u64,
    /// Dernière génération vue, et depuis quand (pour attendre le calme).
    vue: u64,
    vue_le: f64,
    /// Classeur trop grand : la relecture discrète se tait.
    trop_grand: bool,
    remarques: Vec<Remarque>,
    /// Cellules à souligner : (feuille, cellule) → grave.
    cellules: HashMap<(usize, CellRef), bool>,
}

/// Soulignement ondulé au bas d'une cellule, comme une faute d'orthographe.
fn vague(p: &egui::Painter, cr: Rect, couleur: Color32, k: f32) {
    let pas = (3.0 * k).max(2.0);
    let haut = (1.6 * k).max(1.0);
    let y = cr.bottom() - haut - 2.0;
    let (debut, fin) = (cr.left() + 3.0, cr.right() - 3.0);
    if fin <= debut {
        return;
    }
    let mut points = Vec::new();
    let mut x = debut;
    let mut bas = true;
    while x <= fin {
        points.push(Pos2::new(x, if bas { y + haut } else { y - haut }));
        x += pas;
        bas = !bas;
    }
    p.add(egui::Shape::line(points, Stroke::new(1.2, couleur)));
}

impl CalcApp {
    /// Relit le classeur en arrière-plan s'il a changé et que la saisie est calme.
    fn relecture_discrete(&mut self, ctx: &egui::Context) {
        let d = &mut self.discrete;
        if !d.active {
            if d.relue != 0 {
                *d = RelectureDiscrete::default();
            }
            return;
        }
        let g = self.wb.generation();
        if g == d.relue {
            return;
        }
        if g != d.vue {
            d.vue = g;
            d.vue_le = self.now;
        }
        let attente = RELECTURE_DELAI - (self.now - d.vue_le);
        if self.edit.is_some() || attente > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(attente.max(0.1)));
            return;
        }
        d.relue = g;
        match self.wb.relecture_discrete() {
            Some(remarques) => {
                d.cellules = self
                    .wb
                    .cellules_signalees(&remarques)
                    .into_iter()
                    .map(|c| ((c.feuille, c.cellule), c.grave))
                    .collect();
                d.remarques = remarques;
                d.trop_grand = false;
            }
            None => {
                d.remarques.clear();
                d.cellules.clear();
                d.trop_grand = true;
            }
        }
    }

    /// Les remarques de la relecture discrète qui concernent cette cellule.
    /// Chaque note dit si c'est une erreur de calcul (déjà expliquée par l'info-bulle
    /// des formules en clair).
    fn notes_relecture(&self, cell: CellRef) -> Vec<(bool, String)> {
        let d = &self.discrete;
        if !d.active || !d.cellules.contains_key(&(self.sheet, cell)) {
            return Vec::new();
        }
        d.remarques
            .iter()
            .filter(|r| {
                r.feuille() == self.sheet
                    && match r {
                        Remarque::LigneEnDouble { ligne, .. } => *ligne == cell.row,
                        Remarque::TotalIncomplet {
                            cellule, oubliees, ..
                        } => *cellule == cell || oubliees.contains(&cell),
                        _ => r.cellule() == cell,
                    }
            })
            .take(3)
            .map(|r| {
                (
                    matches!(r, Remarque::Erreur { .. }),
                    remarque_texte(&self.wb, r),
                )
            })
            .collect()
    }

    /// Pastille de la barre d'état : « 2 points à vérifier », ou une coche discrète.
    fn pastille_relecture(&mut self, ui: &mut egui::Ui) {
        let d = &self.discrete;
        if !d.active || d.relue == 0 {
            return;
        }
        ui.separator();
        if d.trop_grand {
            ui.label(
                RichText::new(tr("Relecture automatique en pause (très grand classeur)")).weak(),
            )
            .on_hover_text(tr(
                "Données → Relire le classeur… reste disponible à la demande.",
            ));
            return;
        }
        let n = d.remarques.len();
        if n == 0 {
            ui.label(RichText::new("✔").color(Color32::from_rgb(40, 150, 70)))
                .on_hover_text(tr("Le classeur se relit tout seul : rien à signaler."));
            return;
        }
        let texte = if n == 1 {
            tr("1 point à vérifier").to_string()
        } else {
            trf!("{n} points à vérifier", n)
        };
        let graves = d.remarques.iter().any(Remarque::grave);
        let couleur = if graves {
            Color32::from_rgb(0xE0, 0x8A, 0x10)
        } else {
            Color32::from_rgb(0x4A, 0x8A, 0xD8)
        };
        if ui
            .add(egui::Button::new(RichText::new(format!("⚠ {texte}")).color(couleur)).small())
            .on_hover_text(tr(
                "Les cellules concernées sont soulignées. Cliquez pour voir la liste et corriger.",
            ))
            .clicked()
        {
            self.commit();
            self.relecture = Some(self.wb.relire());
        }
    }
}

/// Texte d'une remarque de relecture, dans la langue de l'interface.
fn remarque_texte(wb: &Workbook, r: &Remarque) -> String {
    let lieu = |feuille: usize, cellule: CellRef| {
        let nom = wb.sheets.get(feuille).map_or("", |f| f.name.as_str());
        format!("{nom}!{}", cellule.name())
    };
    match r {
        Remarque::Erreur {
            feuille,
            cellule,
            erreur,
        } => trf!(
            "{lieu} : erreur {code} — {explication}",
            lieu = lieu(*feuille, *cellule),
            code = erreur.code(),
            explication = erreur.description_in(crate::tr::lang())
        ),
        Remarque::NombreEnTexte { feuille, cellule } => trf!(
            "{lieu} : ce nombre est écrit comme du texte, les totaux l'ignoreraient.",
            lieu = lieu(*feuille, *cellule)
        ),
        Remarque::FormuleIncoherente {
            feuille,
            cellule,
            attendue,
        } => trf!(
            "{lieu} : la formule diffère de ses voisines (attendu : {formule}).",
            lieu = lieu(*feuille, *cellule),
            formule = attendue
        ),
        Remarque::ValeurTapee {
            feuille,
            cellule,
            attendue,
        } => trf!(
            "{lieu} : valeur tapée à la main au milieu de formules (attendu : {formule}).",
            lieu = lieu(*feuille, *cellule),
            formule = attendue
        ),
        Remarque::LigneEnDouble {
            feuille,
            ligne,
            premiere,
        } => trf!(
            "{nom} : la ligne {ligne} est identique à la ligne {premiere}.",
            nom = wb.sheets.get(*feuille).map_or("", |f| f.name.as_str()),
            ligne = ligne + 1,
            premiere = premiere + 1
        ),
        Remarque::TotalDecale {
            feuille,
            cellule,
            en_ligne: true,
            visee,
            bonne,
            ..
        } => trf!(
            "{lieu} : ce total compte la ligne {visee} au lieu de la sienne (ligne {bonne}), contrairement à ses voisins.",
            lieu = lieu(*feuille, *cellule),
            visee = visee + 1,
            bonne = bonne + 1
        ),
        Remarque::TotalDecale {
            feuille,
            cellule,
            visee,
            bonne,
            ..
        } => trf!(
            "{lieu} : ce total compte la colonne {visee} au lieu de la sienne (colonne {bonne}), contrairement à ses voisins.",
            lieu = lieu(*feuille, *cellule),
            visee = varium_calc::col_name(*visee),
            bonne = varium_calc::col_name(*bonne)
        ),
        Remarque::TotalIncomplet {
            feuille,
            cellule,
            oubliees,
            place,
            ..
        } => {
            let lieu = lieu(*feuille, *cellule);
            let cellules = match oubliees.as_slice() {
                [premiere, .., derniere] if oubliees.len() > 3 => {
                    format!("{} … {}", premiere.name(), derniere.name())
                }
                _ => oubliees
                    .iter()
                    .map(CellRef::name)
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            match (oubliees.as_slice(), place) {
                ([seule], PlaceOubli::Fin) => trf!(
                    "{lieu} : ce total ne compte pas {cellule}, tapée juste après sa liste.",
                    lieu = lieu,
                    cellule = seule.name()
                ),
                ([seule], PlaceOubli::Debut) => trf!(
                    "{lieu} : ce total ne compte pas {cellule}, en tête de sa liste.",
                    lieu = lieu,
                    cellule = seule.name()
                ),
                ([seule], _) => trf!(
                    "{lieu} : ce total saute {cellule}, au milieu de sa liste.",
                    lieu = lieu,
                    cellule = seule.name()
                ),
                (_, PlaceOubli::Fin) => trf!(
                    "{lieu} : ce total ne compte pas les {n} dernières valeurs de sa liste ({cellules}).",
                    lieu = lieu,
                    n = oubliees.len(),
                    cellules = cellules
                ),
                (_, PlaceOubli::Debut) => trf!(
                    "{lieu} : ce total ne compte pas les {n} premières valeurs de sa liste ({cellules}).",
                    lieu = lieu,
                    n = oubliees.len(),
                    cellules = cellules
                ),
                _ => trf!(
                    "{lieu} : ce total ne compte pas {n} valeurs de sa liste ({cellules}).",
                    lieu = lieu,
                    n = oubliees.len(),
                    cellules = cellules
                ),
            }
        }
    }
}

/// Ce que fera le bouton « Corriger » d'une remarque (info-bulle).
fn correction_texte(r: &Remarque) -> String {
    match r {
        Remarque::Erreur { .. } => String::new(),
        Remarque::NombreEnTexte { .. } => tr("Transformer en vrai nombre.").to_string(),
        Remarque::FormuleIncoherente { attendue, .. } | Remarque::ValeurTapee { attendue, .. } => {
            trf!("Remplacer par {formule}", formule = attendue)
        }
        Remarque::TotalIncomplet {
            attendue,
            place: PlaceOubli::Fin,
            ..
        } => trf!("Prolonger le total : {formule}", formule = attendue),
        Remarque::TotalIncomplet { attendue, .. } => {
            trf!("Compléter le total : {formule}", formule = attendue)
        }
        Remarque::LigneEnDouble { .. } => {
            tr("Supprimer cette ligne (gardée si des formules l'utilisent).").to_string()
        }
        Remarque::TotalDecale {
            attendue,
            en_ligne: true,
            ..
        } => trf!("Compter sa propre ligne : {formule}", formule = attendue),
        Remarque::TotalDecale { attendue, .. } => {
            trf!("Compter sa propre colonne : {formule}", formule = attendue)
        }
    }
}

impl CalcApp {
    fn relecture_ui(&mut self, ctx: &egui::Context) {
        let Some(remarques) = self.relecture.take() else {
            return;
        };
        let mut open = true;
        let mut aller: Option<(usize, CellRef)> = None;
        let mut relancer = false;
        // Correction demandée : une remarque, ou toutes (`None`).
        let mut corriger: Option<Option<usize>> = None;
        let corrigeables = remarques.iter().filter(|r| r.corrigeable()).count();
        crate::tactile::fenetre(egui::Window::new(tr("Relire le classeur")), ctx)
            .id(egui::Id::unique("calc-relecture"))
            .open(&mut open)
            .default_width(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                if remarques.is_empty() {
                    ui.label(
                        RichText::new(tr("✔ Rien à signaler : le classeur est prêt."))
                            .color(Color32::from_rgb(40, 150, 70)),
                    );
                } else {
                    ui.label(tr(
                        "Avant d'envoyer, voici ce que votre destinataire pourrait remarquer. Cliquez sur une ligne pour aller à la cellule.",
                    ));
                    if remarques.len() >= varium_calc::MAX_REMARQUES {
                        ui.label(RichText::new(tr("La liste est tronquée : corrigez, puis relisez.")).weak());
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (i, r) in remarques.iter().enumerate() {
                            let (icone, couleur) = if r.grave() {
                                ("⚠", Color32::from_rgb(200, 120, 20))
                            } else {
                                ("ℹ", Color32::GRAY)
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icone).color(couleur));
                                if ui.link(remarque_texte(&self.wb, r)).clicked() {
                                    aller = Some((r.feuille(), r.cellule()));
                                }
                                if r.corrigeable()
                                    && ui
                                        .small_button(tr("Corriger"))
                                        .on_hover_text(correction_texte(r))
                                        .clicked()
                                {
                                    corriger = Some(Some(i));
                                }
                            });
                        }
                    });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if corrigeables > 0
                        && ui
                            .button(trf!("✨ Tout corriger ({n})", n = corrigeables))
                            .on_hover_text(tr(
                                "Corrige tout ce qui peut l'être d'un coup. Les erreurs de calcul restent à vérifier à la main. Ctrl+Z annule.",
                            ))
                            .clicked()
                    {
                        corriger = Some(None);
                    }
                    if ui.button(tr("Relire à nouveau")).clicked() {
                        relancer = true;
                    }
                });
            });
        if let Some(quoi) = corriger {
            self.commit();
            let avant = self.wb.clone();
            let faites = match quoi {
                Some(i) => remarques
                    .get(i)
                    .map_or(0, |r| usize::from(self.wb.corriger(r))),
                None => self.wb.corriger_tout(&remarques),
            };
            if faites > 0 {
                // Une seule étape d'annulation pour tout le lot.
                self.undo.push(avant);
                if self.undo.len() > 100 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.notify(
                    ctx,
                    trf!(
                        "{n} correction(s) faite(s) — Ctrl+Z pour annuler.",
                        n = faites
                    ),
                    false,
                );
            } else {
                self.notify(
                    ctx,
                    tr("Rien n'a été changé : la cellule a été modifiée depuis la relecture, ou la ligne est utilisée par des formules."),
                    true,
                );
            }
            self.relecture = Some(self.wb.relire());
            return;
        }
        if let Some((feuille, cellule)) = aller
            && feuille < self.wb.sheets.len()
        {
            self.sheet = feuille;
            self.cur = cellule;
            self.anchor = cellule;
        }
        if relancer {
            self.commit();
            self.relecture = Some(self.wb.relire());
        } else if open {
            self.relecture = Some(remarques);
        }
    }
}

// ---------------------------------------------------------------- Pourquoi cette valeur a changé ?

impl CalcApp {
    /// Ouvre « Pourquoi cette valeur a changé ? » pour la cellule active.
    fn ouvrir_pourquoi(&mut self) {
        self.commit();
        let e = self.wb.pourquoi(self.sheet, self.cur, &self.repere);
        self.pourquoi = Some((e, self.wb.generation()));
    }

    /// « Repartir d'ici » : les valeurs actuelles deviennent le point de comparaison.
    fn nouveau_repere(&mut self, ctx: &egui::Context) {
        self.commit();
        self.repere = self.wb.repere();
        if let Some((e, _)) = &self.pourquoi {
            let (f, c) = (e.feuille, e.cellule);
            self.pourquoi = Some((self.wb.pourquoi(f, c, &self.repere), self.wb.generation()));
        }
        self.notify(
            ctx,
            tr("Les valeurs actuelles servent désormais de point de comparaison."),
            false,
        );
    }

    /// Valeur d'une cellule écrite avec son format, « (vide) » pour une cellule vide.
    fn valeur_lisible(&self, feuille: usize, cellule: CellRef, v: &Value) -> String {
        if v.is_empty() {
            return tr("(vide)").to_string();
        }
        varium_calc::format_value(v, self.wb.format(feuille, cellule).number)
    }

    /// Écart signé (« +30,00 », « −12 ») écrit avec le format de la cellule.
    fn ecart_lisible(&self, feuille: usize, cellule: CellRef, ecart: Option<f64>) -> String {
        match ecart {
            Some(d) if d != 0.0 => {
                let n = varium_calc::format_value(
                    &Value::Number(d.abs()),
                    self.wb.format(feuille, cellule).number,
                );
                format!(" ({}{n})", if d > 0.0 { "+" } else { "−" })
            }
            _ => String::new(),
        }
    }

    fn lieu(&self, feuille: usize, cellule: CellRef) -> String {
        if feuille == self.sheet {
            cellule.name()
        } else {
            let nom = self.wb.sheets.get(feuille).map_or("", |f| f.name.as_str());
            format!("{nom}!{}", cellule.name())
        }
    }

    /// Une ligne de la liste : lien vers la cellule, ancienne → nouvelle valeur.
    fn ligne_source(&self, ui: &mut egui::Ui, s: &SourceChangee) -> bool {
        let mut clic = false;
        ui.horizontal_wrapped(|ui| {
            let (icone, couleur) = match s.nature {
                NatureChangement::Saisie => ("✏", Color32::from_rgb(0xE0, 0x8A, 0x10)),
                NatureChangement::Formule => ("ƒ", Color32::from_rgb(0xE0, 0x8A, 0x10)),
                NatureChangement::Recalcul => ("↻", Color32::from_rgb(0x4A, 0x8A, 0xD8)),
            };
            ui.label(RichText::new(icone).color(couleur));
            clic = ui
                .link(self.lieu(s.feuille, s.cellule))
                .on_hover_text(tr("Aller à la cellule"))
                .clicked();
            let avant = self.valeur_lisible(s.feuille, s.cellule, &s.avant);
            let apres = self.valeur_lisible(s.feuille, s.cellule, &s.apres);
            let ecart = self.ecart_lisible(s.feuille, s.cellule, s.ecart());
            ui.label(format!("{avant} → {apres}{ecart}"));
            if s.nature == NatureChangement::Formule {
                let vide = tr("(vide)");
                let f = |t: &str| {
                    if t.is_empty() {
                        vide.to_string()
                    } else {
                        t.to_string()
                    }
                };
                ui.label(
                    RichText::new(trf!(
                        "formule réécrite : {avant} → {apres}",
                        avant = f(&s.saisie_avant),
                        apres = f(&s.saisie_apres)
                    ))
                    .weak(),
                );
            }
        });
        clic
    }

    fn pourquoi_ui(&mut self, ctx: &egui::Context) {
        let Some((mut e, generation)) = self.pourquoi.take() else {
            return;
        };
        // Le classeur a changé depuis : l'explication est refaite.
        if generation != self.wb.generation() {
            e = self.wb.pourquoi(e.feuille, e.cellule, &self.repere);
        }
        let mut open = true;
        let mut aller: Option<(usize, CellRef)> = None;
        let mut action: Option<CalcAction> = None;
        crate::tactile::fenetre(egui::Window::new(tr("Pourquoi cette valeur a changé ?")), ctx)
            .id(egui::Id::unique("calc-pourquoi"))
            .open(&mut open)
            .default_width(480.0)
            // À droite, pour laisser voir la grille et ses cellules encadrées.
            .pivot(Align2::RIGHT_TOP)
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-16.0, 130.0))
            .resizable(true)
            .show(ctx, |ui| {
                let lieu = self.lieu(e.feuille, e.cellule);
                let avant = self.valeur_lisible(e.feuille, e.cellule, &e.avant);
                let apres = self.valeur_lisible(e.feuille, e.cellule, &e.apres);
                if e.a_change() {
                    let ecart = self.ecart_lisible(e.feuille, e.cellule, e.ecart());
                    ui.label(RichText::new(format!("{lieu} : {avant} → {apres}{ecart}")).strong().size(16.0));
                } else {
                    ui.label(RichText::new(format!("{lieu} : {apres}")).strong().size(16.0));
                    ui.label(if e.causes.is_empty() {
                        tr("Cette valeur n'a pas changé depuis l'ouverture du classeur.")
                    } else {
                        tr("Même valeur qu'à l'ouverture, mais des modifications se compensent :")
                    });
                }
                ui.label(
                    RichText::new(tr(
                        "Comparé au classeur tel qu'il était à l'ouverture (ou au dernier « Repartir d'ici »).",
                    ))
                    .weak()
                    .small(),
                );
                ui.separator();
                if e.causes.is_empty() {
                    if e.a_change() {
                        ui.label(tr(
                            "Aucune saisie n'a changé : la valeur dépend de la date du jour, du hasard ou de taux de change (AUJOURDHUI, ALEA, DEVISE…).",
                        ));
                    } else if !e.etapes.is_empty() {
                        ui.label(tr("Des calculs intermédiaires ont bougé, mais pas leurs données."));
                    }
                } else {
                    ui.label(
                        RichText::new(if e.causes.len() == 1 {
                            tr("Ce qui a été modifié (1 cellule) :").to_string()
                        } else {
                            trf!("Ce qui a été modifié ({n} cellules) :", n = e.causes.len())
                        })
                        .strong(),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("pourquoi-causes")
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for s in &e.causes {
                                if self.ligne_source(ui, s) {
                                    aller = Some((s.feuille, s.cellule));
                                }
                            }
                        });
                }
                if !e.etapes.is_empty() {
                    egui::CollapsingHeader::new(trf!(
                        "Étapes du calcul qui ont suivi ({n})",
                        n = e.etapes.len()
                    ))
                    .id_salt("pourquoi-etapes")
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("pourquoi-etapes-liste")
                            .max_height(160.0)
                            .show(ui, |ui| {
                                for s in &e.etapes {
                                    if self.ligne_source(ui, s) {
                                        aller = Some((s.feuille, s.cellule));
                                    }
                                }
                            });
                    });
                }
                if e.tronque {
                    ui.label(
                        RichText::new(tr(
                            "Classeur très grand : seule une partie des cellules a été examinée.",
                        ))
                        .weak(),
                    );
                }
                if !e.causes.is_empty() || !e.etapes.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            "Dans la grille : les modifications sont encadrées en orange, les étapes en pointillés bleus.",
                        ))
                        .weak()
                        .small(),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if (self.sheet, self.cur) != (e.feuille, e.cellule)
                        && ui
                            .button(trf!(
                                "Expliquer {cellule}",
                                cellule = self.lieu(self.sheet, self.cur)
                            ))
                            .on_hover_text(tr("Expliquer la cellule sélectionnée dans la grille."))
                            .clicked()
                    {
                        action = Some(CalcAction::Pourquoi);
                    }
                    if ui
                        .button(tr("Repartir d'ici"))
                        .on_hover_text(tr(
                            "Les valeurs actuelles deviennent le point de comparaison : les changements déjà faits sont oubliés.",
                        ))
                        .clicked()
                    {
                        action = Some(CalcAction::NouveauRepere);
                    }
                });
            });
        if let Some((feuille, cellule)) = aller
            && feuille < self.wb.sheets.len()
        {
            self.sheet = feuille;
            self.cur = cellule;
            self.anchor = cellule;
            self.voir_cellule = true;
        }
        if open {
            self.pourquoi = Some((e, self.wb.generation()));
            if let Some(a) = action {
                self.perform(ctx, a);
            }
        }
    }
}

// ---------------------------------------------------------------- Qui dépend de moi ?

/// Au-delà de ce nombre de cellules remplies, l'aperçu en direct pendant la saisie
/// se tait (la simulation recalcule une copie du classeur) ; la fenêtre reste
/// disponible à la demande.
const APERCU_MAX_CELLULES: usize = 20_000;

impl CalcApp {
    /// Ouvre « Qui dépend de moi ? » pour la cellule active.
    fn ouvrir_qui_depend(&mut self) {
        // La saisie en cours devient la valeur essayée, sans être validée.
        let essai = self
            .edit
            .take()
            .unwrap_or_else(|| self.wb.input(self.sheet, self.cur).to_string());
        let impact = self.wb.impact(self.sheet, self.cur, &essai);
        self.qui_depend = Some(QuiDepend {
            cle: (essai.clone(), self.wb.generation()),
            essai,
            impact,
            focus: true,
        });
    }

    /// Nom lisible d'un dépendant : « Solde · Décembre (C5) », ou l'adresse seule.
    fn nom_dependant(&self, d: &Dependant) -> String {
        let lieu = self.lieu(d.feuille, d.cellule);
        match &d.libelle {
            Some(l) => format!("{l} ({lieu})"),
            None => lieu,
        }
    }

    /// « 1 480 € → 1 250 € (−230 €) » pour un dépendant qui bouge, sa valeur sinon.
    fn valeurs_dependant(&self, d: &Dependant) -> String {
        let apres = self.valeur_lisible(d.feuille, d.cellule, &d.apres);
        if d.change() {
            let avant = self.valeur_lisible(d.feuille, d.cellule, &d.avant);
            let ecart = self.ecart_lisible(d.feuille, d.cellule, d.ecart());
            format!("{avant} → {apres}{ecart}")
        } else {
            apres
        }
    }

    /// La phrase qui résume l'effet d'une modification simulée.
    fn resume_impact(&self, i: &Impact) -> String {
        let n = i.modifies();
        if n == 0 {
            return tr("Ce changement ne modifierait aucun résultat.").to_string();
        }
        match i.principal() {
            Some(p) => {
                let nom = self.nom_dependant(p);
                let valeurs = self.valeurs_dependant(p);
                if n == 1 {
                    trf!(
                        "Ce changement modifierait 1 cellule calculée : {nom} : {valeurs}",
                        nom,
                        valeurs
                    )
                } else {
                    trf!(
                        "Ce changement modifierait {n} cellules calculées, dont {nom} : {valeurs}",
                        n,
                        nom,
                        valeurs
                    )
                }
            }
            None => trf!(
                "Ce changement modifierait {n} étapes du calcul, mais aucun total.",
                n
            ),
        }
    }

    /// Aperçu discret dans la barre d'état pendant la saisie d'une cellule utilisée
    /// par des formules : « ↯ Ce changement modifierait 3 cellules calculées… ».
    fn apercu_saisie(&mut self, ui: &mut egui::Ui) {
        let Some(texte) = self.edit.clone() else {
            self.apercu_impact = None;
            self.apercu_gardes.clear();
            return;
        };
        if texte == self.wb.input(self.sheet, self.cur) {
            self.apercu_gardes.clear();
            return;
        }
        let cle = (self.sheet, self.cur, texte, self.wb.generation());
        if self.apercu_impact.as_ref().is_none_or(|(k, _)| *k != cle) {
            let remplies: usize = self.wb.sheets.iter().map(|f| f.cells().count()).sum();
            let impact =
                (remplies <= APERCU_MAX_CELLULES).then(|| self.wb.impact(cle.0, cle.1, &cle.2));
            // « Garde-fou des totaux » : vérifié sur la même simulation.
            self.apercu_gardes = impact
                .as_ref()
                .map(|i| self.gardes_de_l_apercu(i))
                .unwrap_or_default();
            let impact = impact.filter(|i| !i.dependants.is_empty());
            self.apercu_impact = Some((cle, impact));
        }
        // Un garde-fou menacé passe avant l'aperçu (la barre d'état est étroite).
        if !self.apercu_gardes.is_empty() {
            self.alerte_saisie(ui);
            return;
        }
        let Some((_, Some(impact))) = &self.apercu_impact else {
            return;
        };
        let resume = self.resume_impact(impact);
        ui.separator();
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("↯ {resume}")).color(Color32::from_rgb(0x8A, 0x5C, 0xD0)),
                )
                .small()
                .frame(false),
            )
            .on_hover_text(tr(
                "Aperçu de ce que la saisie en cours ferait bouger. Cliquez pour le détail (Données → Qui dépend de moi ?…).",
            ))
            .clicked()
        {
            self.ouvrir_qui_depend();
        }
    }

    /// Une ligne de la liste : lien vers la cellule, libellé, valeurs.
    fn ligne_dependant(&self, ui: &mut egui::Ui, d: &Dependant, simule: bool) -> bool {
        let mut clic = false;
        ui.horizontal_wrapped(|ui| {
            let (icone, couleur) = if d.total {
                ("Σ", Color32::from_rgb(40, 150, 70))
            } else {
                ("↻", Color32::from_rgb(0x4A, 0x8A, 0xD8))
            };
            ui.label(RichText::new(icone).color(couleur));
            clic = ui
                .link(self.nom_dependant(d))
                .on_hover_text(tr("Aller à la cellule"))
                .clicked();
            let valeurs = RichText::new(self.valeurs_dependant(d));
            ui.label(if simule && d.change() {
                valeurs.color(Color32::from_rgb(0xE0, 0x8A, 0x10))
            } else if simule {
                valeurs.weak()
            } else {
                valeurs
            });
        });
        clic
    }

    fn qui_depend_ui(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.qui_depend.take() else {
            return;
        };
        let (feuille, cellule) = (q.impact.feuille, q.impact.cellule);
        if feuille >= self.wb.sheets.len() {
            return;
        }
        // L'essai ou le classeur a changé : l'impact est refait.
        let cle = (q.essai.clone(), self.wb.generation());
        if cle != q.cle {
            q.impact = self.wb.impact(feuille, cellule, &q.essai);
            q.cle = cle;
        }
        let mut open = true;
        let mut aller: Option<(usize, CellRef)> = None;
        let mut appliquer = false;
        let mut analyser = false;
        crate::tactile::fenetre(egui::Window::new(tr("Qui dépend de moi ?")), ctx)
            .id(egui::Id::unique("calc-qui-depend"))
            .open(&mut open)
            .default_width(480.0)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-16.0, 130.0))
            .resizable(true)
            .show(ctx, |ui| {
                let i = &q.impact;
                let lieu = self.lieu(feuille, cellule);
                let titre = match self.wb.libelle(feuille, cellule) {
                    Some(l) => format!("{l} ({lieu})"),
                    None => lieu,
                };
                ui.label(RichText::new(titre).strong().size(16.0));
                if i.dependants.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            "✔ Aucune formule n'utilise cette cellule : la modifier ne fera rien bouger ailleurs.",
                        ))
                        .color(Color32::from_rgb(40, 150, 70)),
                    );
                } else {
                    let totaux = i.totaux().count();
                    ui.label(trf!(
                        "Utilisée par {n} formules, dont {totaux} au bout de la chaîne (les totaux).",
                        n = i.dependants.len(),
                        totaux
                    ));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Essayer une autre valeur :"));
                    let champ = ui.add(
                        egui::TextEdit::singleline(&mut q.essai)
                            .desired_width(160.0)
                            .hint_text(tr("(vide)")),
                    );
                    if q.focus {
                        champ.request_focus();
                        q.focus = false;
                    }
                    if ui
                        .button(tr("Effacer"))
                        .on_hover_text(tr("Voir ce que deviendraient les totaux si la cellule était vidée."))
                        .clicked()
                    {
                        q.essai.clear();
                    }
                    if ui
                        .button(tr("Valeur actuelle"))
                        .on_hover_text(tr("Revenir à la saisie actuelle de la cellule."))
                        .clicked()
                    {
                        q.essai = self.wb.input(feuille, cellule).to_string();
                    }
                });
                ui.label(
                    RichText::new(tr(
                        "Rien n'est modifié tant que vous ne cliquez pas sur « Appliquer ».",
                    ))
                    .weak()
                    .small(),
                );
                let simule = i.simule();
                if simule && !i.dependants.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.resume_impact(i)).strong());
                }
                if !i.dependants.is_empty() {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("qui-depend-totaux")
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for d in i.totaux() {
                                if self.ligne_dependant(ui, d, simule) {
                                    aller = Some((d.feuille, d.cellule));
                                }
                            }
                        });
                    let etapes = i.dependants.len() - i.totaux().count();
                    if etapes > 0 {
                        egui::CollapsingHeader::new(trf!(
                            "Étapes intermédiaires ({n})",
                            n = etapes
                        ))
                        .id_salt("qui-depend-etapes")
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("qui-depend-etapes-liste")
                                .max_height(160.0)
                                .show(ui, |ui| {
                                    for d in i.dependants.iter().filter(|d| !d.total) {
                                        if self.ligne_dependant(ui, d, simule) {
                                            aller = Some((d.feuille, d.cellule));
                                        }
                                    }
                                });
                        });
                    }
                    if i.tronque {
                        ui.label(
                            RichText::new(tr(
                                "Classeur très grand : seule une partie des cellules a été examinée.",
                            ))
                            .weak(),
                        );
                    }
                    ui.label(
                        RichText::new(tr(
                            "Dans la grille : la cellule étudiée est encadrée en violet, les totaux en vert, les étapes en pointillés bleus.",
                        ))
                        .weak()
                        .small(),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if simule
                        && ui
                            .button(tr("Appliquer cette valeur"))
                            .on_hover_text(tr("Écrire la valeur essayée dans la cellule (annulable)."))
                            .clicked()
                    {
                        appliquer = true;
                    }
                    if (self.sheet, self.cur) != (feuille, cellule)
                        && ui
                            .button(trf!(
                                "Analyser {cellule}",
                                cellule = self.lieu(self.sheet, self.cur)
                            ))
                            .on_hover_text(tr("Étudier la cellule sélectionnée dans la grille."))
                            .clicked()
                    {
                        analyser = true;
                    }
                });
            });
        if appliquer {
            self.edit = None;
            self.snapshot();
            self.wb.set_input(feuille, cellule, &q.essai);
            q.essai = self.wb.input(feuille, cellule).to_string();
            self.notify(
                ctx,
                tr("Valeur appliquée. Ctrl+Z pour revenir en arrière."),
                false,
            );
        }
        if let Some((f, c)) = aller
            && f < self.wb.sheets.len()
        {
            self.commit();
            self.sheet = f;
            self.cur = c;
            self.anchor = c;
            self.voir_cellule = true;
        }
        if analyser {
            self.ouvrir_qui_depend();
        } else if open {
            self.qui_depend = Some(q);
        }
    }
}

// ---------------------------------------------------------------- Mise en forme conditionnelle

/// État de la boîte « Mise en forme conditionnelle ».
struct CondDialog {
    /// Règle modifiée (index dans la liste de la feuille) ; `None` : nouvelle règle.
    editing: Option<usize>,
    draft: CondFormat,
    range_text: String,
}

impl CondDialog {
    fn new(range: Range) -> Self {
        Self {
            editing: None,
            draft: CondFormat {
                range,
                rule: CondRule::Compare {
                    op: CompareOp::Gt,
                    value: "0".into(),
                    value2: String::new(),
                },
                style: CondStyle {
                    fill: Some([0xFB, 0xDD, 0xE4]),
                    color: Some([0x9C, 0x00, 0x06]),
                    ..CondStyle::default()
                },
            },
            range_text: range.name(),
        }
    }

    fn edit(i: usize, cf: &CondFormat) -> Self {
        Self {
            editing: Some(i),
            draft: cf.clone(),
            range_text: cf.range.name(),
        }
    }
}

enum CondAction {
    Select(usize),
    New,
    Add,
    Save(usize),
    Move(usize, usize),
    Delete(usize),
}

fn ranges_meet(a: Range, b: Range) -> bool {
    a.start.row <= b.end.row
        && b.start.row <= a.end.row
        && a.start.col <= b.end.col
        && b.start.col <= a.end.col
}

const RULE_KINDS: [&str; 16] = [
    n_("La valeur de la cellule est…"),
    n_("Le texte contient…"),
    n_("Le texte commence par…"),
    n_("Le texte finit par…"),
    n_("La cellule est vide"),
    n_("La cellule n'est pas vide"),
    n_("La cellule contient une erreur"),
    n_("Les N plus grandes valeurs"),
    n_("Les N plus petites valeurs"),
    n_("Au-dessus de la moyenne"),
    n_("Au-dessous de la moyenne"),
    n_("Échelle de deux couleurs"),
    n_("Échelle de trois couleurs"),
    n_("Barre de données"),
    n_("Valeurs en double"),
    n_("Valeurs uniques"),
];

fn rule_kind(r: &CondRule) -> usize {
    match r {
        CondRule::Compare { .. } => 0,
        CondRule::Contains { .. } => 1,
        CondRule::BeginsWith { .. } => 2,
        CondRule::EndsWith { .. } => 3,
        CondRule::Empty => 4,
        CondRule::NotEmpty => 5,
        CondRule::Error => 6,
        CondRule::Top { bottom: false, .. } => 7,
        CondRule::Top { bottom: true, .. } => 8,
        CondRule::Average { above: true } => 9,
        CondRule::Average { above: false } => 10,
        CondRule::ColorScale { mid: None, .. } => 11,
        CondRule::ColorScale { mid: Some(_), .. } => 12,
        CondRule::DataBar { .. } => 13,
        CondRule::Duplicate { unique: false } => 14,
        CondRule::Duplicate { unique: true } => 15,
    }
}

/// Règle d'une autre sorte, en gardant le texte ou le nombre déjà saisi.
fn rule_for_kind(k: usize, old: &CondRule) -> CondRule {
    let text = match old {
        CondRule::Contains { text }
        | CondRule::BeginsWith { text }
        | CondRule::EndsWith { text } => text.clone(),
        CondRule::Compare { value, .. } => value.clone(),
        _ => String::new(),
    };
    let n = match old {
        CondRule::Top { n, .. } => *n,
        _ => 10,
    };
    match k {
        0 => CondRule::Compare {
            op: CompareOp::Gt,
            value: if text.is_empty() { "0".into() } else { text },
            value2: String::new(),
        },
        1 => CondRule::Contains { text },
        2 => CondRule::BeginsWith { text },
        3 => CondRule::EndsWith { text },
        4 => CondRule::Empty,
        5 => CondRule::NotEmpty,
        6 => CondRule::Error,
        7 | 8 => CondRule::Top {
            n,
            bottom: k == 8,
            percent: false,
        },
        9 | 10 => CondRule::Average { above: k == 9 },
        11 => CondRule::ColorScale {
            min: [0xF8, 0x69, 0x6B],
            mid: None,
            max: [0x63, 0xBE, 0x7B],
        },
        12 => CondRule::ColorScale {
            min: [0xF8, 0x69, 0x6B],
            mid: Some([0xFF, 0xEB, 0x84]),
            max: [0x63, 0xBE, 0x7B],
        },
        14 | 15 => CondRule::Duplicate { unique: k == 15 },
        _ => CondRule::DataBar {
            color: [0x63, 0x8E, 0xC6],
        },
    }
}

/// Paramètres de la condition (lignes de la grille du formulaire).
fn rule_params_ui(ui: &mut egui::Ui, rule: &mut CondRule) {
    match rule {
        CondRule::Compare { op, value, value2 } => {
            ui.label(tr("Opérateur"));
            egui::ComboBox::from_id_salt("calc-cond-op")
                .width(260.0)
                .selected_text(labels::compare(*op))
                .show_ui(ui, |ui| {
                    for o in CompareOp::ALL {
                        ui.selectable_value(op, o, labels::compare(o));
                    }
                });
            ui.end_row();
            ui.label(tr("Valeur"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(value)
                        .desired_width(110.0)
                        .hint_text(tr("10, 1,5, texte…")),
                );
                if op.two_values() {
                    ui.label(tr("et"));
                    ui.add(egui::TextEdit::singleline(value2).desired_width(110.0));
                }
            });
            ui.end_row();
        }
        CondRule::Contains { text }
        | CondRule::BeginsWith { text }
        | CondRule::EndsWith { text } => {
            ui.label(tr("Texte"));
            ui.add(egui::TextEdit::singleline(text).desired_width(200.0));
            ui.end_row();
        }
        CondRule::Top { n, percent, .. } => {
            ui.label(tr("Nombre"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(n).range(1..=1000));
                ui.checkbox(percent, tr("en pourcentage"));
            });
            ui.end_row();
        }
        CondRule::ColorScale { min, mid, max } => {
            ui.label(tr("Couleurs"));
            ui.horizontal(|ui| {
                ui.label(tr("minimum"));
                ui.color_edit_button_srgb(min);
                if let Some(m) = mid {
                    ui.label(tr("médiane"));
                    ui.color_edit_button_srgb(m);
                }
                ui.label(tr("maximum"));
                ui.color_edit_button_srgb(max);
            });
            ui.end_row();
        }
        CondRule::DataBar { color } => {
            ui.label(tr("Couleur"));
            ui.color_edit_button_srgb(color);
            ui.end_row();
        }
        _ => {}
    }
}

/// Style appliqué : fond, couleur du texte, gras, italique.
fn style_ui(ui: &mut egui::Ui, style: &mut CondStyle) {
    let color_row = |ui: &mut egui::Ui, label: &str, c: &mut Option<[u8; 3]>, default: [u8; 3]| {
        ui.label(label);
        ui.horizontal(|ui| {
            let mut on = c.is_some();
            if ui.checkbox(&mut on, "").changed() {
                *c = on.then_some(default);
            }
            if let Some(col) = c {
                ui.color_edit_button_srgb(col);
            } else {
                ui.label(RichText::new(tr("inchangé")).weak());
            }
        });
        ui.end_row();
    };
    color_row(ui, tr("Fond"), &mut style.fill, [0xFB, 0xDD, 0xE4]);
    color_row(ui, tr("Texte"), &mut style.color, [0x9C, 0x00, 0x06]);
    ui.label(tr("Police"));
    ui.horizontal(|ui| {
        ui.checkbox(&mut style.bold, tr("Gras"));
        ui.checkbox(&mut style.italic, tr("Italique"));
    });
    ui.end_row();
}

/// Aperçu d'une règle : une cellule mise en forme, un dégradé ou des barres.
fn paint_cond_preview(ui: &egui::Ui, r: Rect, cf: &CondFormat) {
    let p = ui.painter_at(r);
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let bg = ui.visuals().extreme_bg_color;
    p.rect_filled(r, 3.0, bg);
    match &cf.rule {
        CondRule::ColorScale { min, mid, max } => {
            let n = 24;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                let c = match mid {
                    Some(m) if t < 0.5 => lerp_rgb(*min, *m, t * 2.0),
                    Some(m) => lerp_rgb(*m, *max, (t - 0.5) * 2.0),
                    None => lerp_rgb(*min, *max, t),
                };
                let w = r.width() / n as f32;
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.left() + w * i as f32, r.top()),
                        Vec2::new(w + 0.5, r.height()),
                    ),
                    0.0,
                    rgb(c),
                );
            }
        }
        CondRule::DataBar { color } => {
            for (i, f) in [0.35f32, 0.7, 1.0].iter().enumerate() {
                let h = r.height() / 3.0;
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.left() + 2.0, r.top() + h * i as f32 + 1.0),
                        Vec2::new((r.width() - 4.0) * f, h - 2.0),
                    ),
                    1.5,
                    rgb(*color),
                );
            }
        }
        _ => {
            let s = cf.style;
            if let Some(f) = s.fill {
                p.rect_filled(r, 3.0, rgb(f));
            }
            let ink = match (s.color, s.fill) {
                (Some(c), _) => rgb(c),
                (None, Some([a, b, c])) if (a as u32 + b as u32 + c as u32) > 450 => {
                    Color32::from_gray(25)
                }
                _ => ui.visuals().text_color(),
            };
            let family = crate::fonts::family(varium_core::DocFont::Sans, s.bold, false);
            let mut job = egui::text::LayoutJob::single_section(
                tr("AaBb 123").to_string(),
                egui::TextFormat {
                    font_id: FontId::new((r.height() * 0.6).clamp(8.0, 13.0), family),
                    color: ink,
                    italics: s.italic,
                    ..Default::default()
                },
            );
            job.wrap.max_width = f32::INFINITY;
            let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
            let pos = r.center() - g.size() / 2.0;
            p.galley(pos, g, ink);
        }
    }
    p.rect_stroke(
        r,
        3.0,
        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Inside,
    );
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

/// Ce qui sert à dessiner les cellules pendant une image.
struct GridPaint {
    cond: varium_calc::CondFormatter,
    sel: Range,
    accent: Color32,
    line: Color32,
    ink: Color32,
    cols: u32,
    /// Largeur de chaque colonne affichée.
    widths: Vec<f32>,
    /// Zoom de la grille.
    k: f32,
}

/// Octets d'un fichier binaire ouvert (XLSX, ODS) : relus sur le disque, ou
/// retrouvés à partir du texte décodé (UTF-8 ou Windows-1252, sans perte).
fn file_bytes(path: Option<&std::path::Path>, content: &str) -> Vec<u8> {
    if let Some(bytes) = path.and_then(|p| std::fs::read(p).ok()) {
        return bytes;
    }
    const HIGH: [char; 32] = CP1252_HIGH;
    let decoded: Option<Vec<u8>> = content
        .chars()
        .map(|c| match HIGH.iter().position(|h| *h == c) {
            Some(i) => Some(0x80 + i as u8),
            None => u8::try_from(u32::from(c)).ok(),
        })
        .collect();
    decoded.unwrap_or_else(|| content.as_bytes().to_vec())
}

/// Caractères de Windows-1252 pour les octets 0x80 à 0x9F.
const CP1252_HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

fn sel_contains(r: Range, at: CellRef) -> bool {
    at.row >= r.start.row && at.row <= r.end.row && at.col >= r.start.col && at.col <= r.end.col
}

const FILLS: [(&str, Option<[u8; 3]>); 7] = [
    (n_("Aucune"), None),
    (n_("Jaune"), Some([0xFF, 0xF2, 0xB3])),
    (n_("Vert"), Some([0xD8, 0xF0, 0xD3])),
    (n_("Bleu"), Some([0xDB, 0xE8, 0xFB])),
    (n_("Rose"), Some([0xFB, 0xDD, 0xE4])),
    (n_("Gris"), Some([0xEC, 0xEC, 0xEC])),
    (n_("Orange"), Some([0xFD, 0xE4, 0xC8])),
];

const SERIES: [Color32; 6] = [
    Color32::from_rgb(0x1F, 0x5F, 0xBF),
    Color32::from_rgb(0xE0, 0x7A, 0x1F),
    Color32::from_rgb(0x2E, 0x9E, 0x5B),
    Color32::from_rgb(0xC0, 0x3A, 0x5A),
    Color32::from_rgb(0x7B, 0x4F, 0xB5),
    Color32::from_rgb(0x1A, 0x9C, 0xB0),
];

/// Les données d'un graphique : étiquettes (1re colonne si du texte), séries (colonnes
/// numériques, nommées par la 1re ligne si c'est du texte).
struct ChartData {
    labels: Vec<String>,
    series: Vec<(String, Vec<f64>)>,
}

fn chart_data(wb: &Workbook, sheet: usize, r: Range) -> ChartData {
    let text_at =
        |row: u32, col: u32| matches!(wb.value(sheet, CellRef::new(row, col)), Value::Text(_));
    // Une ligne de titres : du texte au-dessus des colonnes de nombres (la première
    // colonne peut contenir les étiquettes).
    let value_cols = if r.end.col > r.start.col {
        r.start.col + 1
    } else {
        r.start.col
    };
    let header =
        (value_cols..=r.end.col).any(|c| text_at(r.start.row, c)) && r.end.row > r.start.row;
    let first_row = if header { r.start.row + 1 } else { r.start.row };
    // Étiquettes : du texte dans la première colonne, ou une chronologie (dates,
    // ou nombres à pas régulier sous un titre, devant au moins deux séries).
    let chronologie = || {
        let v: Vec<f64> = (first_row..=r.end.row)
            .map_while(
                |row| match wb.value(sheet, CellRef::new(row, r.start.col)) {
                    Value::Number(x) if x.is_finite() => Some(x),
                    _ => None,
                },
            )
            .collect();
        let dates = wb
            .format(sheet, CellRef::new(first_row, r.start.col))
            .number
            == NumberFormat::Date;
        let pas = v.get(1).zip(v.first()).map(|(b, a)| b - a);
        v.len() >= 3
            && v.len() as u32 == r.end.row - first_row + 1
            && (dates
                || (header
                    && r.end.col >= r.start.col + 2
                    && pas.is_some_and(|p| {
                        p > 0.0 && v.windows(2).all(|w| ((w[1] - w[0]) - p).abs() < 1e-9)
                    })))
    };
    let label_col = r.end.col > r.start.col
        && ((first_row..=r.end.row).any(|row| text_at(row, r.start.col)) || chronologie());
    let first_col = if label_col {
        r.start.col + 1
    } else {
        r.start.col
    };
    let rows: Vec<u32> = (first_row..=r.end.row).take(200).collect();
    let labels = rows
        .iter()
        .map(|&row| {
            if label_col {
                wb.display(sheet, CellRef::new(row, r.start.col))
            } else {
                (row + 1).to_string()
            }
        })
        .collect();
    let series = (first_col..=r.end.col)
        .take(6)
        .map(|c| {
            let name = if header {
                wb.display(sheet, CellRef::new(r.start.row, c))
            } else {
                varium_calc::col_name(c)
            };
            let vals = rows
                .iter()
                .map(|&row| match wb.value(sheet, CellRef::new(row, c)) {
                    Value::Number(x) if x.is_finite() => x,
                    _ => 0.0,
                })
                .collect();
            (name, vals)
        })
        .collect();
    ChartData { labels, series }
}

/// Couleur de la série `i`, un peu éclaircie en thème sombre.
fn series_color(i: usize, dark: bool) -> Color32 {
    let c = SERIES[i % SERIES.len()];
    if dark {
        let l = |x: u8| (u16::from(x) + (255 - u16::from(x)) / 4) as u8;
        Color32::from_rgb(l(c.r()), l(c.g()), l(c.b()))
    } else {
        c
    }
}

/// Graduations « rondes » entre `lo` et `hi` (bornes élargies).
fn nice_ticks(lo: f64, hi: f64) -> (f64, f64, Vec<f64>) {
    let (lo, hi) = if hi - lo < 1e-12 {
        (lo - 0.5, hi + 0.5)
    } else {
        (lo, hi)
    };
    let raw = (hi - lo) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag);
    let start = (lo / step).floor() * step;
    let end = (hi / step).ceil() * step;
    let mut ticks = Vec::new();
    let mut v = start;
    while v <= end + step * 0.5 && ticks.len() < 30 {
        ticks.push(v);
        v += step;
    }
    (start, end, ticks)
}

fn tick_label(v: f64) -> String {
    varium_core::filters::format_number((v * 1000.0).round() / 1000.0, None)
}

/// Aire sous une courbe, en morceaux convexes (trapèzes, triangles au croisement).
fn area_segments(p: &egui::Painter, pts: &[(f32, f32, f64)], base_y: f32, base: f64, c: Color32) {
    for w in pts.windows(2) {
        let (x0, y0, v0) = w[0];
        let (x1, y1, v1) = w[1];
        let side0 = v0 >= base;
        let side1 = v1 >= base;
        if side0 == side1 || (v1 - v0).abs() < 1e-12 {
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(x0, base_y),
                    Pos2::new(x0, y0),
                    Pos2::new(x1, y1),
                    Pos2::new(x1, base_y),
                ],
                c,
                Stroke::NONE,
            ));
        } else {
            let t = ((base - v0) / (v1 - v0)) as f32;
            let xm = x0 + (x1 - x0) * t;
            for tri in [
                [
                    Pos2::new(x0, base_y),
                    Pos2::new(x0, y0),
                    Pos2::new(xm, base_y),
                ],
                [
                    Pos2::new(xm, base_y),
                    Pos2::new(x1, y1),
                    Pos2::new(x1, base_y),
                ],
            ] {
                p.add(egui::Shape::convex_polygon(tri.to_vec(), c, Stroke::NONE));
            }
        }
    }
}

fn draw_chart(ui: &egui::Ui, rect: Rect, kind: ChartKind, d: &ChartData) {
    let p = ui.painter_at(rect);
    let ink = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let surface = ui.visuals().extreme_bg_color;
    let dark = ui.visuals().dark_mode;
    let font = FontId::proportional(11.5);
    p.rect_filled(rect, 6.0, surface);
    if d.series.is_empty() || d.labels.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr("Sélectionnez des nombres (avec leurs titres)"),
            font,
            weak,
        );
        return;
    }
    let pie = matches!(kind, ChartKind::Secteurs | ChartKind::Anneau);
    // Nuage de points : la première série donne les abscisses (s'il y en a une autre).
    let scatter_x = kind == ChartKind::Nuage && d.series.len() >= 2;
    let shown: Vec<(usize, &(String, Vec<f64>))> = d
        .series
        .iter()
        .enumerate()
        .skip(usize::from(scatter_x))
        .collect();

    // Légende (sur plusieurs lignes si besoin)
    let legend: Vec<(String, Color32)> = if pie {
        d.labels
            .iter()
            .take(24)
            .enumerate()
            .map(|(i, l)| (l.clone(), series_color(i, dark)))
            .collect()
    } else {
        shown
            .iter()
            .map(|(i, (name, _))| (name.clone(), series_color(*i, dark)))
            .collect()
    };
    let (mut lx, mut ly) = (rect.left() + 10.0, rect.top() + 10.0);
    for (name, c) in &legend {
        let g = p.layout_no_wrap(name.clone(), font.clone(), ink);
        let w = g.size().x.min(180.0) + 30.0;
        if lx + w > rect.right() - 6.0 && lx > rect.left() + 10.0 {
            lx = rect.left() + 10.0;
            ly += 16.0;
        }
        p.rect_filled(
            Rect::from_min_size(Pos2::new(lx, ly + 1.0), Vec2::splat(10.0)),
            2.0,
            *c,
        );
        p.with_clip_rect(Rect::from_min_size(
            Pos2::new(lx + 14.0, ly - 2.0),
            Vec2::new(w - 18.0, 16.0),
        ))
        .galley(Pos2::new(lx + 14.0, ly - 1.0), g, ink);
        lx += w;
    }
    let top = ly + 22.0;

    if pie {
        let vals: Vec<f64> = d.series[0].1.iter().map(|v| v.max(0.0)).collect();
        let total: f64 = vals.iter().sum();
        let plot = Rect::from_min_max(
            Pos2::new(rect.left() + 10.0, top),
            rect.max - Vec2::splat(10.0),
        );
        if total <= 0.0 || plot.height() < 20.0 {
            return;
        }
        let center = plot.center();
        let radius = (plot.width().min(plot.height()) / 2.0 - 4.0).max(10.0);
        let inner = if kind == ChartKind::Anneau {
            radius * 0.55
        } else {
            0.0
        };
        let at = |a: f32, r: f32| center + Vec2::new(a.cos(), a.sin()) * r;
        let mut a0 = -std::f32::consts::FRAC_PI_2;
        for (i, v) in vals.iter().enumerate() {
            let sweep = (*v / total) as f32 * std::f32::consts::TAU;
            let steps = ((sweep / 0.05).ceil() as usize).max(2);
            let c = series_color(i, dark);
            // Un maillage par part : pas de jointures visibles entre les morceaux.
            let mut mesh = egui::Mesh::default();
            for s in 0..steps {
                let a = a0 + sweep * s as f32 / steps as f32;
                let b = a0 + sweep * (s + 1) as f32 / steps as f32;
                let i = mesh.vertices.len() as u32;
                mesh.colored_vertex(at(a, inner), c);
                mesh.colored_vertex(at(a, radius), c);
                mesh.colored_vertex(at(b, radius), c);
                mesh.colored_vertex(at(b, inner), c);
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i, i + 2, i + 3);
            }
            p.add(egui::Shape::mesh(mesh));
            // Séparation des parts
            p.line_segment([at(a0, inner), at(a0, radius)], Stroke::new(1.5, surface));
            let mid = a0 + sweep / 2.0;
            if sweep > 0.3 {
                p.text(
                    at(
                        mid,
                        (radius + inner) / 2.0 + if inner > 0.0 { 0.0 } else { radius * 0.12 },
                    ),
                    Align2::CENTER_CENTER,
                    format!("{:.0} %", v / total * 100.0),
                    font.clone(),
                    Color32::WHITE,
                );
            }
            a0 += sweep;
        }
        if inner > 0.0 {
            p.text(
                center,
                Align2::CENTER_CENTER,
                trf!("Total\n{v}", v = tick_label(total)),
                FontId::proportional(13.0),
                ink,
            );
        }
        return;
    }

    let n = d.labels.len();
    let grid = Stroke::new(1.0, weak.gamma_multiply(0.3));
    let axis = Stroke::new(1.0, weak.gamma_multiply(0.8));

    if kind == ChartKind::Nuage {
        let xs: Vec<f64> = if scatter_x {
            d.series[0].1.clone()
        } else {
            (1..=n).map(|i| i as f64).collect()
        };
        let (mut xlo, mut xhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for x in &xs {
            xlo = xlo.min(*x);
            xhi = xhi.max(*x);
        }
        let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (_, (_, v)) in &shown {
            for y in v {
                ylo = ylo.min(*y);
                yhi = yhi.max(*y);
            }
        }
        if !xlo.is_finite() || !ylo.is_finite() {
            return;
        }
        let (xlo, xhi, xt) = nice_ticks(xlo, xhi);
        let (ylo, yhi, yt) = nice_ticks(ylo, yhi);
        let plot = Rect::from_min_max(
            Pos2::new(rect.left() + 56.0, top),
            Pos2::new(rect.right() - 16.0, rect.bottom() - 30.0),
        );
        let x_of = |x: f64| plot.left() + ((x - xlo) / (xhi - xlo)) as f32 * plot.width();
        let y_of = |y: f64| plot.bottom() - ((y - ylo) / (yhi - ylo)) as f32 * plot.height();
        for v in &yt {
            let y = y_of(*v);
            p.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                grid,
            );
            p.text(
                Pos2::new(plot.left() - 4.0, y),
                Align2::RIGHT_CENTER,
                tick_label(*v),
                font.clone(),
                weak,
            );
        }
        for v in &xt {
            let x = x_of(*v);
            p.line_segment(
                [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                grid,
            );
            p.text(
                Pos2::new(x, plot.bottom() + 4.0),
                Align2::CENTER_TOP,
                tick_label(*v),
                font.clone(),
                weak,
            );
        }
        p.line_segment([plot.left_bottom(), plot.right_bottom()], axis);
        p.line_segment([plot.left_top(), plot.left_bottom()], axis);
        for (si, (_, vals)) in &shown {
            let c = series_color(*si, dark);
            for (x, y) in xs.iter().zip(vals) {
                p.circle_filled(Pos2::new(x_of(*x), y_of(*y)), 4.0, c);
            }
        }
        return;
    }

    // Bornes des valeurs (empilées : sommes par catégorie)
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    if kind == ChartKind::Empilees {
        for i in 0..n {
            let (mut pos, mut neg) = (0.0, 0.0);
            for (_, v) in &d.series {
                let x = v.get(i).copied().unwrap_or(0.0);
                if x >= 0.0 {
                    pos += x;
                } else {
                    neg += x;
                }
            }
            hi = hi.max(pos);
            lo = lo.min(neg);
        }
    } else {
        for (_, v) in &d.series {
            for x in v {
                lo = lo.min(*x);
                hi = hi.max(*x);
            }
        }
    }
    let (lo, hi, ticks) = nice_ticks(lo, hi);
    let ns = d.series.len();

    if kind == ChartKind::BarresH {
        let label_w = d
            .labels
            .iter()
            .map(|l| p.layout_no_wrap(l.clone(), font.clone(), weak).size().x)
            .fold(0.0f32, f32::max)
            .clamp(20.0, 140.0);
        let plot = Rect::from_min_max(
            Pos2::new(rect.left() + label_w + 14.0, top),
            Pos2::new(rect.right() - 20.0, rect.bottom() - 30.0),
        );
        let x_of = |v: f64| plot.left() + ((v - lo) / (hi - lo)) as f32 * plot.width();
        for v in &ticks {
            let x = x_of(*v);
            p.line_segment(
                [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                grid,
            );
            p.text(
                Pos2::new(x, plot.bottom() + 4.0),
                Align2::CENTER_TOP,
                tick_label(*v),
                font.clone(),
                weak,
            );
        }
        let slot = plot.height() / n as f32;
        let x0 = x_of(0.0f64.clamp(lo, hi));
        for (i, l) in d.labels.iter().enumerate() {
            let y = plot.top() + slot * (i as f32 + 0.5);
            if n <= 30 || i % (n / 15).max(1) == 0 {
                p.with_clip_rect(Rect::from_min_max(
                    Pos2::new(rect.left(), plot.top() - 8.0),
                    Pos2::new(plot.left() - 2.0, plot.bottom() + 8.0),
                ))
                .text(
                    Pos2::new(plot.left() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    l,
                    font.clone(),
                    weak,
                );
            }
            let bh = slot * 0.8 / ns as f32;
            for (si, (_, vals)) in d.series.iter().enumerate() {
                let v = vals.get(i).copied().unwrap_or(0.0);
                let y0 = plot.top() + slot * i as f32 + slot * 0.1 + bh * si as f32;
                let x1 = x_of(v);
                p.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x0.min(x1), y0),
                        Pos2::new(x0.max(x1), y0 + (bh - 1.0).max(1.0)),
                    ),
                    2.0,
                    series_color(si, dark),
                );
            }
        }
        p.line_segment(
            [Pos2::new(x0, plot.top()), Pos2::new(x0, plot.bottom())],
            axis,
        );
        return;
    }

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 56.0, top),
        Pos2::new(rect.right() - 14.0, rect.bottom() - 30.0),
    );
    let y_of = |v: f64| plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height();
    for v in &ticks {
        let y = y_of(*v);
        p.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            grid,
        );
        p.text(
            Pos2::new(plot.left() - 4.0, y),
            Align2::RIGHT_CENTER,
            tick_label(*v),
            font.clone(),
            weak,
        );
    }
    let slot = plot.width() / n as f32;
    for (i, l) in d.labels.iter().enumerate() {
        if n <= 24 || i % (n / 12).max(1) == 0 {
            p.text(
                Pos2::new(plot.left() + slot * (i as f32 + 0.5), plot.bottom() + 4.0),
                Align2::CENTER_TOP,
                l,
                font.clone(),
                weak,
            );
        }
    }
    let base = 0.0f64.clamp(lo, hi);
    let y0 = y_of(base);
    match kind {
        ChartKind::Empilees => {
            for i in 0..n {
                let (mut pos, mut neg) = (0.0f64, 0.0f64);
                let x0 = plot.left() + slot * i as f32 + slot * 0.2;
                for (si, (_, vals)) in d.series.iter().enumerate() {
                    let v = vals.get(i).copied().unwrap_or(0.0);
                    let (from, to) = if v >= 0.0 {
                        pos += v;
                        (pos - v, pos)
                    } else {
                        neg += v;
                        (neg - v, neg)
                    };
                    let (a, b) = (y_of(from), y_of(to));
                    p.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x0, a.min(b)),
                            Pos2::new(x0 + slot * 0.6, a.max(b)),
                        ),
                        1.0,
                        series_color(si, dark),
                    );
                }
            }
        }
        ChartKind::Barres => {
            for (si, (_, vals)) in d.series.iter().enumerate() {
                let bw = slot * 0.8 / ns as f32;
                for (i, v) in vals.iter().enumerate() {
                    let x0 = plot.left() + slot * i as f32 + slot * 0.1 + bw * si as f32;
                    let a = y_of(*v);
                    p.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x0, a.min(y0)),
                            Pos2::new(x0 + (bw - 1.0).max(1.0), a.max(y0)),
                        ),
                        2.0,
                        series_color(si, dark),
                    );
                }
            }
        }
        _ => {
            for (si, (_, vals)) in d.series.iter().enumerate() {
                let c = series_color(si, dark);
                let pts: Vec<(f32, f32, f64)> = vals
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (plot.left() + slot * (i as f32 + 0.5), y_of(*v), *v))
                    .collect();
                if kind == ChartKind::Aires {
                    area_segments(&p, &pts, y0, base, c.gamma_multiply(0.35));
                }
                let line: Vec<Pos2> = pts.iter().map(|(x, y, _)| Pos2::new(*x, *y)).collect();
                p.add(egui::Shape::line(line.clone(), Stroke::new(2.5, c)));
                if kind == ChartKind::Courbes {
                    for q in line {
                        p.circle_filled(q, 3.0, c);
                    }
                }
            }
        }
    }
    p.line_segment(
        [Pos2::new(plot.left(), y0), Pos2::new(plot.right(), y0)],
        axis,
    );
}
// ---------------------------------------------------------------- Outils du Classeur
// Modèles, tableau croisé dynamique, relevés bancaires, Gantt, taux de change,
// hauteur des lignes.

/// Zones de la boîte « Tableau croisé dynamique ».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PivotZone {
    Filters,
    Cols,
    Rows,
    Values,
}

impl PivotZone {
    const ALL: [PivotZone; 4] = [
        PivotZone::Filters,
        PivotZone::Cols,
        PivotZone::Rows,
        PivotZone::Values,
    ];

    fn label(self) -> &'static str {
        match self {
            PivotZone::Filters => tr("Filtres"),
            PivotZone::Cols => tr("Colonnes"),
            PivotZone::Rows => tr("Lignes"),
            PivotZone::Values => tr("Valeurs"),
        }
    }
}

/// Ce que l'on glisse : un champ de la liste, ou un champ déjà placé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PivotDrag {
    Field(u32),
    Placed(PivotZone, usize),
}

/// Résultat calculé d'un tableau croisé.
type PivotResult = Result<Vec<Vec<PivotCell>>, PivotError>;
/// Réponse du téléchargement des taux (texte XML ou erreur).
type FetchSlot = Arc<Mutex<Option<Result<String, String>>>>;

/// Boîte « Tableau croisé dynamique ».
struct PivotDialog {
    spec: PivotTable,
    /// Tableau existant modifié : feuille et coin.
    editing: Option<(usize, CellRef)>,
    names: Vec<String>,
    dates: Vec<bool>,
    numeric: Vec<bool>,
    /// Valeurs de chaque champ (filtres), calculées à la demande.
    values: BTreeMap<u32, Vec<String>>,
    new_sheet: bool,
    target: String,
    preview: Option<(PivotTable, PivotResult)>,
}

impl PivotDialog {
    fn new(wb: &Workbook, spec: PivotTable, editing: Option<(usize, CellRef)>) -> Self {
        let names = spec.field_names(wb);
        let n = names.len() as u32;
        let dates = (0..n).map(|c| spec.is_date_field(wb, c)).collect();
        let sheet = wb.sheet_index(&spec.source_sheet).unwrap_or(0);
        let numeric = (0..n)
            .map(|c| {
                let col = spec.source.start.col + c;
                (spec.source.start.row + 1..=spec.source.end.row.min(spec.source.start.row + 20))
                    .any(|r| matches!(wb.value(sheet, CellRef::new(r, col)), Value::Number(_)))
            })
            .collect();
        let target = match editing {
            Some((_, at)) => at.name(),
            None => wb
                .free_spot(
                    sheet,
                    CellRef::new(spec.source.start.row, spec.source.end.col.saturating_add(2)),
                    12,
                    4,
                )
                .name(),
        };
        Self {
            spec,
            new_sheet: editing.is_none(),
            editing,
            names,
            dates,
            numeric,
            values: BTreeMap::new(),
            target,
            preview: None,
        }
    }

    fn take(&mut self, zone: PivotZone, i: usize) -> Option<u32> {
        let s = &mut self.spec;
        match zone {
            PivotZone::Filters => (i < s.filters.len()).then(|| s.filters.remove(i).col),
            PivotZone::Cols => (i < s.cols.len()).then(|| s.cols.remove(i).col),
            PivotZone::Rows => (i < s.rows.len()).then(|| s.rows.remove(i).col),
            PivotZone::Values => (i < s.values.len()).then(|| s.values.remove(i).col),
        }
    }

    fn put(&mut self, zone: PivotZone, col: u32) {
        let date = self.dates.get(col as usize).copied().unwrap_or(false);
        let numeric = self.numeric.get(col as usize).copied().unwrap_or(false);
        let s = &mut self.spec;
        match zone {
            PivotZone::Filters => {
                if !s.filters.iter().any(|f| f.col == col) {
                    s.filters.push(PivotFilter {
                        col,
                        hidden: Vec::new(),
                    });
                }
            }
            PivotZone::Cols | PivotZone::Rows => {
                let f = PivotField {
                    col,
                    group: if date {
                        PivotGroup::Month
                    } else {
                        PivotGroup::None
                    },
                };
                if zone == PivotZone::Cols {
                    s.cols.push(f);
                } else {
                    s.rows.push(f);
                }
            }
            PivotZone::Values => s.values.push(PivotValue {
                col,
                agg: if numeric && !date {
                    PivotAgg::Sum
                } else {
                    PivotAgg::Count
                },
            }),
        }
    }

    fn len(&self, zone: PivotZone) -> usize {
        match zone {
            PivotZone::Filters => self.spec.filters.len(),
            PivotZone::Cols => self.spec.cols.len(),
            PivotZone::Rows => self.spec.rows.len(),
            PivotZone::Values => self.spec.values.len(),
        }
    }

    fn col_at(&self, zone: PivotZone, i: usize) -> u32 {
        let s = &self.spec;
        match zone {
            PivotZone::Filters => s.filters[i].col,
            PivotZone::Cols => s.cols[i].col,
            PivotZone::Rows => s.rows[i].col,
            PivotZone::Values => s.values[i].col,
        }
    }
}

fn group_label(g: PivotGroup) -> &'static str {
    match g {
        PivotGroup::None => tr("Sans regroupement"),
        PivotGroup::Month => tr("Par mois"),
        PivotGroup::Quarter => tr("Par trimestre"),
        PivotGroup::Year => tr("Par année"),
        PivotGroup::Range { .. } => tr("Par tranches"),
    }
}

/// Boîte « Taux de change ».
struct RatesDialog {
    base: String,
    date: String,
    rows: Vec<(String, String)>,
    /// Téléchargement des taux de la BCE en cours.
    fetch: Option<FetchSlot>,
    fetched: Option<varium_calc::RatesTable>,
    error: Option<String>,
}

impl RatesDialog {
    fn new(t: &varium_calc::RatesTable) -> Self {
        Self {
            base: t.base_code().to_string(),
            date: t.date.clone(),
            rows: t
                .rates
                .iter()
                .map(|(k, v)| (k.clone(), number_text(*v)))
                .collect(),
            fetch: None,
            fetched: None,
            error: None,
        }
    }
}

/// Fichier choisi pour l'import d'un relevé : (nom, texte) ou erreur.
type BankInbox = Arc<Mutex<Option<(String, String)>>>;

/// Octets d'un fichier texte : UTF-8, sinon Windows-1252.
fn decode_text(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => e
            .into_bytes()
            .iter()
            .map(|&b| match b {
                0x80..=0x9F => CP1252_HIGH[(b - 0x80) as usize],
                b => b as char,
            })
            .collect(),
    }
}

/// Exécute une tâche asynchrone (dialogue de fichier de rfd) dans le fil
/// courant.
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// Barres d'un planning de Gantt, avec la ligne du jour.
fn draw_gantt(ui: &egui::Ui, rect: Rect, tasks: &[varium_calc::GanttTask], today: f64) {
    let p = ui.painter_at(rect);
    let ink = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let dark = ui.visuals().dark_mode;
    let font = FontId::proportional(11.5);
    p.rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
    if tasks.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr("Sélectionnez des tâches avec leurs dates de début et de fin"),
            font,
            weak,
        );
        return;
    }
    let lo = tasks.iter().map(|t| t.start).fold(f64::INFINITY, f64::min);
    let hi = tasks
        .iter()
        .map(|t| t.end + 1.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (hi - lo).max(1.0);
    let label_w = (rect.width() * 0.32).clamp(60.0, 180.0);
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + label_w + 8.0, rect.top() + 26.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
    );
    let x_of = |d: f64| plot.left() + ((d - lo) / span) as f32 * plot.width();
    let n = tasks.len().min(60);
    let row = (plot.height() / n as f32).clamp(6.0, 34.0);
    // Graduations : début de chaque mois (ou chaque semaine sur un projet court).
    let grid = Stroke::new(1.0, weak.gamma_multiply(0.35));
    let mut d = lo.floor();
    let mut last_label = f32::NEG_INFINITY;
    while d <= hi && d - lo < 5000.0 {
        let Some((y, m, day)) = varium_calc::serial_to_ymd(d) else {
            break;
        };
        let mark = if span > 70.0 {
            day == 1
        } else {
            (d - 2.0).rem_euclid(7.0) == 0.0
        };
        if mark {
            let x = x_of(d);
            p.line_segment(
                [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                grid,
            );
            if x - last_label > 46.0 {
                let label = if span > 70.0 {
                    format!("{m:02}/{y}")
                } else {
                    format!("{day:02}/{m:02}")
                };
                p.text(
                    Pos2::new(x + 2.0, rect.top() + 8.0),
                    Align2::LEFT_TOP,
                    label,
                    font.clone(),
                    weak,
                );
                last_label = x;
            }
        }
        d += 1.0;
    }
    for (i, t) in tasks.iter().take(n).enumerate() {
        let y = plot.top() + i as f32 * row;
        let c = series_color(i, dark);
        let bar = Rect::from_min_max(
            Pos2::new(x_of(t.start), y + row * 0.18),
            Pos2::new(x_of(t.end + 1.0).max(x_of(t.start) + 2.0), y + row * 0.82),
        );
        p.rect_filled(bar, 3.0, c);
        let g = p.layout_no_wrap(t.name.clone(), font.clone(), ink);
        let clip = Rect::from_min_max(
            Pos2::new(rect.left() + 6.0, y),
            Pos2::new(rect.left() + label_w, y + row),
        );
        p.with_clip_rect(clip).galley(
            Pos2::new(rect.left() + 6.0, y + (row - g.size().y) / 2.0),
            g,
            ink,
        );
    }
    // Ligne du jour.
    if (lo..=hi).contains(&today) {
        let x = x_of(today);
        let red = Color32::from_rgb(0xD0, 0x30, 0x2A);
        p.line_segment(
            [Pos2::new(x, plot.top() - 4.0), Pos2::new(x, plot.bottom())],
            Stroke::new(2.0, red),
        );
        p.text(
            Pos2::new(x + 3.0, plot.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            tr("Aujourd'hui"),
            font,
            red,
        );
    }
}

impl CalcApp {
    // ---------------- Graphiques enregistrés ----------------

    /// Montre le graphique enregistré avec la feuille active, s'il y en a un.
    fn show_sheet_chart(&mut self) {
        if let Some(c) = self
            .wb
            .sheets
            .get(self.sheet)
            .and_then(|s| s.charts.first())
        {
            self.chart = Some(Chart {
                kind: ChartKind::from_key(&c.kind),
                sheet: self.sheet,
                range: c.range,
            });
        }
    }

    /// Après l'ouverture d'un classeur : tableaux croisés actualisés, première
    /// feuille, graphique enregistré.
    fn after_load(&mut self) {
        if self.wb.sheets.iter().any(|s| !s.pivots.is_empty()) {
            self.wb.refresh_pivots(crate::tr::lang());
        }
        self.sheet = 0;
        self.cur = CellRef::new(0, 0);
        self.anchor = self.cur;
        self.chart = None;
        self.show_sheet_chart();
        self.repere = self.wb.repere();
        self.pourquoi = None;
        self.qui_depend = None;
        self.apercu_impact = None;
        self.apercu_gardes.clear();
        self.garde_dlg = None;
        self.devines = garde::GardesDevines::default();
        // « La facture qui se numérote » : modèle ou ancienne facture ouverte.
        self.verifier_numero();
    }

    // ---------------- Modèles ----------------

    /// Les modèles de classeurs : (identifiant, nom et description dans la
    /// langue de l'interface, pictogramme). Pour le centre de démarrage.
    pub fn templates() -> Vec<(&'static str, String, String, &'static str)> {
        let lang = crate::tr::lang();
        varium_calc::templates()
            .iter()
            .map(|t| {
                (
                    t.id,
                    t.name(lang).to_string(),
                    t.description(lang).to_string(),
                    t.icon,
                )
            })
            .collect()
    }

    /// Remplace le classeur par un modèle (voir [`CalcApp::templates`]).
    pub fn new_from_template(&mut self, id: &str) {
        if let Some(wb) = Workbook::from_template(id, crate::tr::lang()) {
            self.commit();
            self.snapshot();
            self.wb = wb;
            self.path = None;
            self.templates_open = false;
            self.after_load();
        }
    }

    fn templates_ui(&mut self, ctx: &egui::Context) {
        if !self.templates_open {
            return;
        }
        let mut open = true;
        let mut chosen = None;
        crate::tactile::fenetre(egui::Window::new(tr("Nouveau depuis un modèle")), ctx)
            .id(egui::Id::unique("calc-templates"))
            .open(&mut open)
            .default_width(560.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Des classeurs prêts à l'emploi, avec formules, mises en forme et graphiques.",
                ));
                ui.add_space(6.0);
                egui::Grid::new("calc-templates-grid")
                    .num_columns(2)
                    .spacing([10.0, 10.0])
                    .show(ui, |ui| {
                        for (i, (id, name, desc, icon)) in Self::templates().into_iter().enumerate()
                        {
                            let b = egui::Button::new(
                                RichText::new(format!("{icon}  {name}")).strong().size(15.0),
                            )
                            .min_size(Vec2::new(250.0, 34.0));
                            if ui.add(b).on_hover_text(&desc).clicked() {
                                chosen = Some(id);
                            }
                            ui.label(RichText::new(desc).weak());
                            let _ = i;
                            ui.end_row();
                        }
                    });
            });
        if let Some(id) = chosen {
            self.new_from_template(id);
            return;
        }
        if !open {
            self.templates_open = false;
        }
    }

    // ---------------- Tableau croisé dynamique ----------------

    fn open_pivot(&mut self, ctx: &egui::Context) {
        self.commit();
        let existing = self.wb.sheets.get(self.sheet).and_then(|sh| {
            sh.pivots.iter().find(|p| {
                let (r, c) = p.written;
                r > 0
                    && c > 0
                    && sel_contains(
                        Range::new(
                            p.at,
                            CellRef::new(p.at.row + r - 1, p.at.col.saturating_add(c - 1)),
                        ),
                        self.cur,
                    )
            })
        });
        if let Some(p) = existing {
            let spec = p.clone();
            let at = p.at;
            self.pivot = Some(PivotDialog::new(&self.wb, spec, Some((self.sheet, at))));
            return;
        }
        let sel = self.selection();
        let source = if sel.start == sel.end {
            self.wb.current_region(self.sheet, self.cur)
        } else {
            sel
        };
        if source.rows() < 2 {
            self.notify(
                ctx,
                tr("Placez-vous dans un tableau avec une ligne de titres et des données."),
                true,
            );
            return;
        }
        let name = self.wb.sheets[self.sheet].name.clone();
        let spec = PivotTable::new(&name, source, CellRef::new(0, 0));
        self.pivot = Some(PivotDialog::new(&self.wb, spec, None));
    }

    fn pivot_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.pivot.take() else {
            return;
        };
        let lang = crate::tr::lang();
        if d.preview.as_ref().is_none_or(|(s, _)| *s != d.spec) {
            let r = d.spec.compute(&self.wb, lang);
            d.preview = Some((d.spec.clone(), r));
        }
        let mut open = true;
        let mut insert = false;
        let mut drops: Vec<(PivotZone, PivotDrag)> = Vec::new();
        let mut removes: Vec<(PivotZone, usize)> = Vec::new();
        let mut adds: Vec<(PivotZone, u32)> = Vec::new();
        let source_label = format!(
            "{}!{}",
            varium_calc::quote_sheet_name(&d.spec.source_sheet),
            d.spec.source.name()
        );
        crate::tactile::fenetre(egui::Window::new(tr("Tableau croisé dynamique")), ctx)
            .id(egui::Id::unique("calc-pivot"))
            .open(&mut open)
            .default_width(760.0)
            .default_height(520.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(trf!("Données : {source}", source = source_label));
                ui.separator();
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    ui.label(RichText::new(tr("Champs")).strong());
                    ui.label(
                        RichText::new(tr(
                            "Glissez les champs dans les zones, ou utilisez le bouton +.",
                        ))
                        .weak(),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("pivot-fields")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            for (i, name) in d.names.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.dnd_drag_source(
                                        egui::Id::unique(("pivot-field", i)),
                                        PivotDrag::Field(i as u32),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(format!("☰ {name}"))
                                                    .selectable(false),
                                            );
                                        },
                                    );
                                    ui.menu_button("+", |ui| {
                                        for z in PivotZone::ALL {
                                            if ui.button(z.label()).clicked() {
                                                adds.push((z, i as u32));
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                            }
                        });
                    ui.separator();
                    for z in PivotZone::ALL {
                        ui.label(RichText::new(z.label()).strong());
                        let frame = egui::Frame::group(ui.style()).inner_margin(6.0);
                        let (_, dropped) = ui.dnd_drop_zone::<PivotDrag, ()>(frame, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.set_min_height(22.0);
                            for k in 0..d.len(z) {
                                let col = d.col_at(z, k);
                                let name = d.names.get(col as usize).cloned().unwrap_or_default();
                                ui.horizontal(|ui| {
                                    ui.dnd_drag_source(
                                        egui::Id::unique(("pivot-placed", z as u8, k)),
                                        PivotDrag::Placed(z, k),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(format!("☰ {name}"))
                                                    .selectable(false),
                                            );
                                        },
                                    );
                                    let date = d.dates.get(col as usize).copied().unwrap_or(false);
                                    let numeric =
                                        d.numeric.get(col as usize).copied().unwrap_or(false);
                                    match z {
                                        PivotZone::Rows | PivotZone::Cols => {
                                            let f = if z == PivotZone::Rows {
                                                &mut d.spec.rows[k]
                                            } else {
                                                &mut d.spec.cols[k]
                                            };
                                            let mut choices = vec![PivotGroup::None];
                                            if date {
                                                choices.extend([
                                                    PivotGroup::Month,
                                                    PivotGroup::Quarter,
                                                    PivotGroup::Year,
                                                ]);
                                            } else if numeric {
                                                choices.push(PivotGroup::Range { step: 100.0 });
                                            }
                                            egui::ComboBox::from_id_salt((
                                                "pivot-group",
                                                z as u8,
                                                k,
                                            ))
                                            .selected_text(group_label(f.group))
                                            .show_ui(
                                                ui,
                                                |ui| {
                                                    for g in choices {
                                                        let on = std::mem::discriminant(&f.group)
                                                            == std::mem::discriminant(&g);
                                                        if ui
                                                            .selectable_label(on, group_label(g))
                                                            .clicked()
                                                            && !on
                                                        {
                                                            f.group = g;
                                                        }
                                                    }
                                                },
                                            );
                                            if let PivotGroup::Range { step } = &mut f.group {
                                                ui.add(
                                                    egui::DragValue::new(step)
                                                        .range(0.001..=1e12)
                                                        .speed(1.0),
                                                )
                                                .on_hover_text(tr("Largeur des tranches"));
                                            }
                                        }
                                        PivotZone::Values => {
                                            let v = &mut d.spec.values[k];
                                            egui::ComboBox::from_id_salt(("pivot-agg", k))
                                                .selected_text(v.agg.label(lang))
                                                .show_ui(ui, |ui| {
                                                    for a in PivotAgg::ALL {
                                                        ui.selectable_value(
                                                            &mut v.agg,
                                                            a,
                                                            a.label(lang),
                                                        );
                                                    }
                                                });
                                        }
                                        PivotZone::Filters => {
                                            let values = d.values.entry(col).or_insert_with(|| {
                                                d.spec.field_values(&self.wb, col)
                                            });
                                            let f = &mut d.spec.filters[k];
                                            let label = if f.hidden.is_empty() {
                                                tr("Tout").to_string()
                                            } else {
                                                trf!("{n} masqué(s)", n = f.hidden.len())
                                            };
                                            ui.menu_button(label, |ui| {
                                                egui::ScrollArea::vertical()
                                                    .max_height(260.0)
                                                    .show(ui, |ui| {
                                                        for v in values.iter() {
                                                            let mut shown = !f.hidden.contains(v);
                                                            let text = if v.is_empty() {
                                                                tr("(vides)")
                                                            } else {
                                                                v.as_str()
                                                            };
                                                            if ui
                                                                .checkbox(&mut shown, text)
                                                                .changed()
                                                            {
                                                                if shown {
                                                                    f.hidden.retain(|h| h != v);
                                                                } else {
                                                                    f.hidden.push(v.clone());
                                                                }
                                                            }
                                                        }
                                                    });
                                            });
                                        }
                                    }
                                    if ui.small_button("✕").on_hover_text(tr("Retirer")).clicked()
                                    {
                                        removes.push((z, k));
                                    }
                                });
                            }
                        });
                        if let Some(p) = dropped {
                            drops.push((z, *p));
                        }
                    }
                    ui.separator();
                    ui.checkbox(&mut d.spec.totals, tr("Totaux généraux"));
                    ui.checkbox(
                        &mut d.spec.subtotals,
                        tr("Sous-totaux (premier champ de lignes)"),
                    );
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut d.new_sheet, true, tr("Nouvelle feuille"));
                        ui.radio_value(&mut d.new_sheet, false, tr("Cellule :"));
                        ui.add_enabled(
                            !d.new_sheet,
                            egui::TextEdit::singleline(&mut d.target).desired_width(70.0),
                        );
                    });

                    let ui = &mut cols[1];
                    ui.label(RichText::new(tr("Aperçu")).strong());
                    match d.preview.as_ref().map(|p| &p.1) {
                        Some(Ok(grid)) => {
                            egui::ScrollArea::both()
                                .id_salt("pivot-preview")
                                .max_height(400.0)
                                .show(ui, |ui| {
                                    egui::Grid::new("pivot-preview-grid").striped(true).show(
                                        ui,
                                        |ui| {
                                            for line in grid.iter().take(60) {
                                                for c in line.iter().take(12) {
                                                    let t =
                                                        RichText::new(varium_calc::format_value(
                                                            &c.value, c.format,
                                                        ));
                                                    ui.label(if c.bold { t.strong() } else { t });
                                                }
                                                ui.end_row();
                                            }
                                        },
                                    );
                                });
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(e.message(lang)).weak());
                        }
                        None => {}
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let ok = matches!(d.preview.as_ref().map(|p| &p.1), Some(Ok(_)));
                    let label = if d.editing.is_some() {
                        tr("Mettre à jour")
                    } else {
                        tr("Insérer")
                    };
                    if ui.add_enabled(ok, egui::Button::new(label)).clicked() {
                        insert = true;
                    }
                });
            });
        for (z, k) in removes.into_iter().rev() {
            d.take(z, k);
        }
        for (z, col) in adds {
            d.put(z, col);
        }
        for (z, p) in drops {
            let col = match p {
                PivotDrag::Field(c) => Some(c),
                PivotDrag::Placed(z0, k) => d.take(z0, k),
            };
            if let Some(c) = col {
                d.put(z, c);
            }
        }
        if insert {
            let target = if d.new_sheet {
                None
            } else {
                match CellRef::parse(&d.target) {
                    Some(c) => Some(c),
                    None => {
                        self.notify(ctx, tr("Cellule de destination invalide (ex. : H1)."), true);
                        self.pivot = Some(d);
                        return;
                    }
                }
            };
            self.snapshot();
            let (sheet, at) = match (target, d.editing) {
                (Some(c), Some((s, _))) => (s, c),
                (Some(c), None) => (self.sheet, c),
                (None, _) => {
                    let s = self.wb.add_sheet();
                    let base = tr("Tableau croisé").to_string();
                    let mut name = base.clone();
                    let mut k = 2;
                    while !self.wb.rename_sheet(s, &name) && k < 1000 {
                        name = format!("{base} {k}");
                        k += 1;
                    }
                    (s, CellRef::new(0, 0))
                }
            };
            // Un tableau modifié et déplacé : l'ancien résultat est effacé.
            if let Some((s, old)) = d.editing
                && (s, old) != (sheet, at)
                && let Some(i) = self.wb.sheets[s].pivots.iter().position(|p| p.at == old)
            {
                let prev = self.wb.sheets[s].pivots.remove(i);
                let end = CellRef::new(
                    prev.at.row + prev.written.0.max(1) - 1,
                    prev.at.col + prev.written.1.max(1) - 1,
                );
                self.wb.clear_range(s, Range::new(prev.at, end));
            }
            let mut spec = d.spec.clone();
            spec.at = at;
            match self.wb.write_pivot(sheet, spec, lang) {
                Ok(r) => {
                    self.sheet = sheet;
                    self.anchor = r.start;
                    self.cur = r.end;
                }
                Err(e) => {
                    self.undo_once();
                    self.redo.clear();
                    self.notify(ctx, e.message(lang), true);
                }
            }
            return;
        }
        if open {
            self.pivot = Some(d);
        }
    }

    fn refresh_pivots(&mut self, ctx: &egui::Context) {
        self.snapshot();
        let n = self.wb.refresh_pivots(crate::tr::lang());
        if n == 0 {
            self.undo.pop();
            self.notify(ctx, tr("Aucun tableau croisé dans ce classeur."), false);
        } else {
            self.notify(ctx, trf!("Tableaux croisés actualisés : {n}", n), false);
        }
    }

    // ---------------- Relevés bancaires ----------------

    fn open_bank_dialog(&mut self, ctx: &egui::Context) {
        let inbox = self.bank_inbox.clone();
        let ctx = ctx.clone();
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(tr("Importer un relevé bancaire"))
            .add_filter(
                tr("Relevé bancaire (CSV, OFX, QIF)"),
                &["csv", "ofx", "qfx", "qif", "txt", "tsv"],
            );
        std::thread::spawn(move || {
            let picked = block_on(async move {
                let f = dialog.pick_file().await?;
                Some((f.file_name(), f.read().await))
            });
            if let Some((name, bytes)) = picked {
                *inbox.lock().unwrap_or_else(|e| e.into_inner()) = Some((name, decode_text(bytes)));
                ctx.request_repaint();
            }
        });
    }

    fn import_bank_text(&mut self, ctx: &egui::Context, name: &str, text: &str) {
        let lang = crate::tr::lang();
        self.commit();
        self.snapshot();
        match self.wb.import_bank_statement(text, lang) {
            Ok(r) => {
                self.sheet = r.summary;
                self.cur = CellRef::new(0, 0);
                self.anchor = self.cur;
                self.show_sheet_chart();
                self.notify(
                    ctx,
                    trf!("{n} opérations importées de « {name} »", n = r.count, name),
                    false,
                );
            }
            Err(e) => {
                self.undo_once();
                self.redo.clear();
                self.notify(ctx, varium_calc::message_in(lang, &e), true);
            }
        }
    }

    fn rules_ui(&mut self, ctx: &egui::Context) {
        let Some(mut rules) = self.rules_dialog.take() else {
            return;
        };
        let lang = crate::tr::lang();
        let mut open = true;
        let mut save = false;
        let mut reclass = false;
        crate::tactile::fenetre(egui::Window::new(tr("Règles de catégories")), ctx)
            .id(egui::Id::unique("calc-bank-rules"))
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Une opération dont le libellé contient le mot-clé va dans la catégorie (le mot-clé le plus long l'emporte).",
                ));
                ui.add_space(4.0);
                let mut remove = None;
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    egui::Grid::new("calc-rules-grid").striped(true).show(ui, |ui| {
                        ui.label(RichText::new(tr("Mot-clé")).strong());
                        ui.label(RichText::new(tr("Catégorie")).strong());
                        ui.end_row();
                        for (i, r) in rules.iter_mut().enumerate() {
                            ui.add(egui::TextEdit::singleline(&mut r.keyword).desired_width(170.0));
                            ui.add(egui::TextEdit::singleline(&mut r.category).desired_width(150.0));
                            if ui.small_button("✕").clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(i) = remove {
                    rules.remove(i);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("+ Ajouter une règle")).clicked() {
                        rules.insert(0, varium_calc::CategoryRule::default());
                    }
                    if ui.button(tr("Règles par défaut")).clicked() {
                        rules = varium_calc::default_rules(lang);
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    save = ui.button(tr("Enregistrer")).clicked();
                    reclass = ui
                        .button(tr("Enregistrer et reclasser la feuille"))
                        .on_hover_text(tr("Reclasse les opérations de la feuille active"))
                        .clicked();
                });
            });
        if save || reclass {
            self.snapshot();
            rules.retain(|r| !r.keyword.trim().is_empty() && !r.category.trim().is_empty());
            self.wb.bank_rules = rules;
            if reclass {
                let n = self.wb.recategorize(self.sheet, lang);
                self.notify(ctx, trf!("Opérations reclassées : {n}", n), false);
            }
            return;
        }
        if open {
            self.rules_dialog = Some(rules);
        }
    }

    // ---------------- Taux de change ----------------

    fn rates_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.rates_dialog.take() else {
            return;
        };
        // Téléchargement terminé ?
        let done = d
            .fetch
            .as_ref()
            .and_then(|f| f.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(res) = done {
            d.fetch = None;
            match res.and_then(|xml| varium_calc::parse_ecb_xml(&xml)) {
                Ok(t) => {
                    d.base = t.base_code().to_string();
                    d.date = t.date.clone();
                    d.rows = t
                        .rates
                        .iter()
                        .map(|(k, v)| (k.clone(), number_text(*v)))
                        .collect();
                    d.fetched = Some(t);
                    d.error = None;
                }
                Err(e) => {
                    d.error = Some(trf!(
                        "Mise à jour impossible (hors ligne ?) : {e}",
                        e = varium_calc::message_in(crate::tr::lang(), &e)
                    ));
                }
            }
        }
        if d.fetch.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut open = true;
        let mut save = false;
        let mut fetch = false;
        crate::tactile::fenetre(egui::Window::new(tr("Taux de change")), ctx)
            .id(egui::Id::unique("calc-rates"))
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Taux utilisés par =DEVISE(montant; \"EUR\"; \"USD\"; [date]) : unités de chaque monnaie pour une unité de la monnaie de référence.",
                ));
                ui.horizontal(|ui| {
                    ui.label(tr("Monnaie de référence :"));
                    ui.add(egui::TextEdit::singleline(&mut d.base).desired_width(60.0));
                    if !d.date.is_empty() {
                        ui.label(RichText::new(trf!("taux du {date}", date = d.date)).weak());
                    }
                });
                let mut remove = None;
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    egui::Grid::new("calc-rates-grid").striped(true).show(ui, |ui| {
                        for (i, (code, rate)) in d.rows.iter_mut().enumerate() {
                            ui.add(egui::TextEdit::singleline(code).desired_width(60.0));
                            ui.add(egui::TextEdit::singleline(rate).desired_width(110.0));
                            if ui.small_button("✕").clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(i) = remove {
                    d.rows.remove(i);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("+ Ajouter une monnaie")).clicked() {
                        d.rows.push((String::new(), String::new()));
                    }
                    if d.fetch.is_some() {
                        ui.spinner();
                    } else if ui
                        .button(tr("Mettre à jour (BCE)"))
                        .on_hover_text(tr("Taux quotidiens de la Banque centrale européenne"))
                        .clicked()
                    {
                        fetch = true;
                    }
                });
                if let Some(e) = &d.error {
                    ui.colored_label(Color32::from_rgb(0xD0, 0x30, 0x2A), e);
                }
                ui.label(
                    RichText::new(tr(
                        "Unités : =CONVERTIR(10; \"km\"; \"mi\"), =CONVERTIR(20; \"C\"; \"F\"), =CONVERTIR(1; \"Go\"; \"Mo\").",
                    ))
                    .weak(),
                );
                ui.separator();
                save = ui.button(tr("Enregistrer")).clicked();
            });
        if fetch {
            let slot = Arc::new(Mutex::new(None));
            d.fetch = Some(slot.clone());
            d.error = None;
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // iPadOS : pas de curl, NSURLSession.
                #[cfg(target_os = "ios")]
                let res = crate::ios::reseau::telecharger(varium_calc::ECB_DAILY_URL, 20.0)
                    .map(|o| String::from_utf8_lossy(&o).into_owned());
                #[cfg(not(target_os = "ios"))]
                let res = std::process::Command::new("curl")
                    .args(["-sS", "-L", "--max-time", "20", varium_calc::ECB_DAILY_URL])
                    .output()
                    .map_err(|e| e.to_string())
                    .and_then(|o| {
                        if o.status.success() {
                            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
                        } else {
                            Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
                        }
                    });
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                ctx.request_repaint();
            });
        }
        if save {
            self.snapshot();
            let mut t = self.wb.rates.clone();
            if let Some(f) = d.fetched.take() {
                t.update(f);
            }
            t.base = d.base.trim().to_uppercase();
            t.date = d.date.clone();
            t.rates = d
                .rows
                .iter()
                .filter_map(|(c, r)| {
                    let c = c.trim().to_uppercase();
                    let r = varium_calc::parse_number(r)?;
                    (!c.is_empty() && r.is_finite() && r > 0.0).then_some((c, r))
                })
                .collect();
            self.wb.rates = t;
            self.wb.invalidate();
            return;
        }
        if open {
            self.rates_dialog = Some(d);
        }
    }

    // ---------------- Lignes ----------------

    /// Hauteur d'une ligne de la feuille active.
    fn row_height(&self, row: u32) -> f32 {
        self.wb
            .sheets
            .get(self.sheet)
            .and_then(|s| s.row_heights.get(&row).copied())
            .filter(|h| h.is_finite() && *h > 0.0)
            .map_or(ROW_H, |h| h.clamp(4.0, 600.0))
    }

    /// Hauteur juste suffisante pour le contenu d'une ligne (texte renvoyé à
    /// la ligne compris).
    fn fit_row(&mut self, ctx: &egui::Context, row: u32) {
        let Some(sh) = self.wb.sheets.get(self.sheet) else {
            return;
        };
        let cells: Vec<(u32, bool)> = sh
            .cells()
            .filter(|(at, c)| at.row == row && !c.input.is_empty())
            .map(|(at, c)| (at.col, c.format.wrap))
            .collect();
        let mut h = ROW_H;
        for (col, wrap) in cells {
            let at = CellRef::new(row, col);
            let text = self.wb.display(self.sheet, at);
            let bold = self.wb.format(self.sheet, at).bold;
            let family = crate::fonts::family(varium_core::DocFont::Sans, bold, false);
            let mut job = egui::text::LayoutJob::simple(
                text,
                FontId::new(14.0, family),
                Color32::WHITE,
                if wrap {
                    (self.col_width(col) - 8.0).max(10.0)
                } else {
                    f32::INFINITY
                },
            );
            job.wrap.max_rows = 200;
            let g = ctx.fonts_mut(|f| f.layout_job(job));
            h = h.max(g.size().y + 8.0);
        }
        if let Some(sh) = self.wb.sheets.get_mut(self.sheet) {
            if (h - ROW_H).abs() < 0.5 {
                sh.row_heights.remove(&row);
            } else {
                sh.row_heights.insert(row, h.min(600.0));
            }
        }
    }

    fn toggle_wrap(&mut self, ctx: &egui::Context) {
        let on = !self.wb.format(self.sheet, self.cur).wrap;
        self.update_format(|f| f.wrap = on);
        let r = self.selection();
        for row in r.start.row..=r.end.row.min(r.start.row + 2000) {
            self.fit_row(ctx, row);
        }
    }

    fn fit_selected_rows(&mut self, ctx: &egui::Context) {
        self.snapshot();
        let r = self.selection();
        for row in r.start.row..=r.end.row.min(r.start.row + 5000) {
            self.fit_row(ctx, row);
        }
    }

    // ---------------- Questions fréquentes ----------------

    /// Les questions posées, les plus fréquentes d'abord (pour la palette).
    pub fn recent_questions(&self) -> Vec<String> {
        self.questions.iter().map(|(q, _)| q.clone()).collect()
    }

    fn remember_question(&mut self, q: &str) {
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        match self
            .questions
            .iter_mut()
            .find(|(x, _)| x.eq_ignore_ascii_case(q))
        {
            Some(e) => e.1 += 1,
            None => self.questions.push((q.to_string(), 1)),
        }
        // Les plus fréquentes d'abord ; à égalité, la plus récente.
        let last = q.to_lowercase();
        self.questions.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| (b.0.to_lowercase() == last).cmp(&(a.0.to_lowercase() == last)))
        });
        self.questions.truncate(MAX_QUESTIONS);
    }
}

/// Les menus du Classeur dans la barre native de macOS (le dernier est « Aide »).
#[cfg(target_os = "macos")]
pub fn native_menus(b: &mut crate::menubar::Builder) -> muda::Result<Vec<muda::Submenu>> {
    use crate::menubar::{MenuAct, clipboard_items, sep};
    use CalcAction as A;
    use muda::{IsMenuItem, Submenu};

    let export = Submenu::with_items(
        tr("Exporter"),
        true,
        &[
            &b.item(tr("Excel (.xlsx)"), A::ExportXlsx, None),
            &b.item(tr("LibreOffice Calc (.ods)"), A::ExportOds, None),
            &b.item(tr("CSV de la feuille (.csv)"), A::ExportCsv, None),
        ],
    )?;
    let file = Submenu::with_items(
        tr("Fichier"),
        true,
        &[
            &b.item(tr("Nouveau classeur"), A::New, Some("Cmd+N")),
            &b.item(tr("Classeur d'exemple"), A::Sample, None),
            &b.item(tr("Nouveau depuis un modèle…"), A::NewFromTemplate, None),
            &b.item(tr("Ouvrir…"), A::Open, Some("Cmd+O")),
            &b.item(tr("Importer un relevé bancaire…"), A::ImportBank, None),
            &sep(),
            &b.item(tr("Enregistrer"), A::Save, Some("Cmd+S")),
            &b.item(tr("Enregistrer sous…"), A::SaveAs, Some("Cmd+Shift+S")),
            &sep(),
            &export,
        ],
    )?;
    let [cut, copy, paste, select_all] = clipboard_items();
    let edit = Submenu::with_items(
        tr("Édition"),
        true,
        &[
            &b.item(tr("Annuler"), A::Undo, Some("Cmd+Z")),
            &b.item(tr("Rétablir"), A::Redo, Some("Cmd+Shift+Z")),
            &sep(),
            &cut,
            &copy,
            &paste,
            &select_all,
            &sep(),
            &b.item(tr("Effacer le contenu"), A::Clear, None),
            &b.item(tr("Recopier vers le bas"), A::FillDown, Some("Cmd+D")),
            &b.item(tr("Recopier à droite"), A::FillRight, None),
            &b.item(tr("Remplissage instantané"), A::FlashFill, Some("Cmd+E")),
            &b.item(tr("Collage spécial…"), A::PasteSpecial, Some("Cmd+Shift+V")),
        ],
    )?;
    let insert = Submenu::with_items(
        tr("Insertion"),
        true,
        &[
            &b.item(tr("Ligne au-dessus"), A::InsertRow, None),
            &b.item(tr("Colonne à gauche"), A::InsertCol, None),
            &sep(),
            &b.item(tr("Supprimer la ligne"), A::DeleteRow, None),
            &b.item(tr("Supprimer la colonne"), A::DeleteCol, None),
            &sep(),
            &b.item(tr("Feuille"), A::NewSheet, None),
            &b.item(tr("Graphique de la sélection"), A::Chart, None),
            &b.item(tr("Fonction…"), A::Functions, None),
            &b.item(
                tr("Assistant de formule…"),
                A::FormulaWizard,
                Some("Shift+F3"),
            ),
        ],
    )?;
    let numbers: Vec<_> = NUMBER_FORMATS
        .iter()
        .map(|&(label, nf)| b.item(tr(label), A::Number(nf), None))
        .collect();
    let fills: Vec<_> = FILLS
        .iter()
        .enumerate()
        .map(|(i, &(name, _))| b.item(tr(name), A::Fill(i), None))
        .collect();
    let fill = Submenu::with_items(
        tr("Couleur de fond"),
        true,
        &fills
            .iter()
            .map(|i| i as &dyn IsMenuItem)
            .collect::<Vec<_>>(),
    )?;
    let format = Submenu::with_items(
        tr("Format"),
        true,
        &numbers
            .iter()
            .map(|i| i as &dyn IsMenuItem)
            .collect::<Vec<_>>(),
    )?;
    format.append_items(&[
        &sep(),
        &b.item(tr("Gras"), A::Bold, Some("Cmd+B")),
        &b.item(tr("Italique"), A::Italic, Some("Cmd+I")),
        &fill,
        &sep(),
        &b.item(tr("Mise en forme conditionnelle…"), A::CondFormat, None),
        &b.item(tr("Mettre sous forme de tableau"), A::FormatAsTable, None),
        &sep(),
        &b.item(tr("Renvoyer à la ligne"), A::WrapText, None),
        &b.item(tr("Hauteur de ligne automatique"), A::AutoFitRows, None),
    ])?;
    let view = Submenu::with_items(
        tr("Affichage"),
        true,
        &[
            &b.item(tr("Figer la première ligne"), A::FreezeRow, None),
            &b.item(tr("Figer la première colonne"), A::FreezeCol, None),
            &b.item(tr("Figer jusqu'à la cellule active"), A::FreezeHere, None),
            &b.item(tr("Libérer les volets"), A::Unfreeze, None),
            &sep(),
            &b.item(
                tr("Formules en clair (info-bulle)"),
                A::ExplainFormulas,
                None,
            ),
            &b.item(
                tr("Le classeur se relit tout seul"),
                A::RelectureDiscrete,
                None,
            ),
            &b.item(tr("Le total suit la liste"), A::TotalSuitListe, None),
            &b.item(tr("La colonne se présente"), A::ColonnePresente, None),
            &b.item(tr("Le tableau se complète"), A::TableauComplete, None),
        ],
    )?;
    let data = Submenu::with_items(
        tr("Données"),
        true,
        &[
            &b.item(tr("Trier par ordre croissant"), A::SortAsc, None),
            &b.item(tr("Trier par ordre décroissant"), A::SortDesc, None),
            &sep(),
            &b.item(tr("Filtre automatique"), A::AutoFilter, Some("Cmd+Shift+L")),
            &b.item(tr("Analyse rapide…"), A::QuickAnalysis, None),
            &b.item(
                tr("Poser une question…"),
                A::AskQuestion,
                Some("Cmd+Shift+Q"),
            ),
            &b.item(tr("Questions fréquentes…"), A::RecentQuestions, None),
            &b.item(tr("Relire le classeur…"), A::Relire, None),
            &b.item(tr("Pourquoi cette valeur a changé ?…"), A::Pourquoi, None),
            &b.item(tr("Qui dépend de moi ?…"), A::QuiDepend, None),
            &b.item(tr("Garde-fou sur la cellule…"), A::GardeFou, None),
            &b.item(tr("Garde-fous suggérés…"), A::GardesDevines, None),
            &sep(),
            &b.item(tr("Tableau croisé dynamique…"), A::Pivot, None),
            &b.item(
                tr("Actualiser les tableaux croisés"),
                A::RefreshPivots,
                None,
            ),
            &b.item(tr("Planning de Gantt"), A::Gantt, None),
            &sep(),
            &b.item(tr("Valeur cible…"), A::GoalSeek, None),
            &b.item(tr("Solveur…"), A::Solver, None),
            &b.item(tr("Feuille de prévision…"), A::ForecastSheet, None),
            &b.item(tr("Anomalies et doublons…"), A::Anomalies, None),
            &sep(),
            &b.item(tr("Importer un relevé bancaire…"), A::ImportBank, None),
            &b.item(tr("Règles de catégories…"), A::BankRules, None),
            &b.item(tr("Taux de change…"), A::ExchangeRates, None),
            &sep(),
            &b.item(tr("Somme automatique"), A::AutoSum, Some("Cmd+Shift+T")),
        ],
    )?;
    let help = Submenu::with_items(
        tr("Aide"),
        true,
        &[
            &b.item(tr("Liste des fonctions"), A::Functions, None),
            &sep(),
            &b.item(tr("Site de Varium"), MenuAct::Website, None),
        ],
    )?;
    Ok(vec![file, edit, insert, format, view, data, help])
}

// ---------------------------------------------------------------------------------
// Pour la suite : palette de commandes, aide-mémoire, accueil et conversions
// ---------------------------------------------------------------------------------

impl CalcApp {
    /// Les commandes du Classeur : (action, libellé en français, groupe en français,
    /// raccourci, `true` si c'est la suite qui doit traiter ce raccourci). Les
    /// libellés passent par `tr` à l'affichage.
    #[allow(clippy::type_complexity)]
    pub fn palette_entries() -> Vec<(
        CalcAction,
        &'static str,
        &'static str,
        Option<egui::KeyboardShortcut>,
        bool,
    )> {
        use CalcAction as A;
        use egui::{KeyboardShortcut as K, Modifiers as M};
        let cmd = M::COMMAND;
        let cmd_shift = M::COMMAND.plus(M::SHIFT);
        let fichier = n_("Fichier");
        let edition = n_("Édition");
        let insertion = n_("Insertion");
        let format = n_("Format");
        let fond = n_("Couleur de fond");
        let affichage = n_("Affichage");
        let donnees = n_("Données");
        let aide = n_("Aide");
        let mut v = vec![
            (
                A::New,
                n_("Nouveau classeur"),
                fichier,
                Some(K::new(cmd, Key::N)),
                true,
            ),
            (A::Sample, n_("Classeur d'exemple"), fichier, None, false),
            (
                A::Open,
                n_("Ouvrir… (classeur, Excel, ODS, CSV)"),
                fichier,
                Some(K::new(cmd, Key::O)),
                true,
            ),
            (
                A::Save,
                n_("Enregistrer"),
                fichier,
                Some(K::new(cmd, Key::S)),
                true,
            ),
            (
                A::SaveAs,
                n_("Enregistrer sous…"),
                fichier,
                Some(K::new(cmd_shift, Key::S)),
                true,
            ),
            (A::ExportXlsx, n_("Excel (.xlsx)"), fichier, None, false),
            (
                A::ExportOds,
                n_("LibreOffice Calc (.ods)"),
                fichier,
                None,
                false,
            ),
            (
                A::ExportCsv,
                n_("CSV de la feuille (.csv)"),
                fichier,
                None,
                false,
            ),
            (
                A::Undo,
                n_("Annuler"),
                edition,
                Some(K::new(cmd, Key::Z)),
                false,
            ),
            (
                A::Redo,
                n_("Rétablir"),
                edition,
                Some(K::new(cmd, Key::Y)),
                false,
            ),
            (
                A::Cut,
                n_("Couper"),
                edition,
                Some(K::new(cmd, Key::X)),
                false,
            ),
            (
                A::Copy,
                n_("Copier"),
                edition,
                Some(K::new(cmd, Key::C)),
                false,
            ),
            (
                A::Paste,
                n_("Coller"),
                edition,
                Some(K::new(cmd, Key::V)),
                false,
            ),
            (
                A::Clear,
                n_("Effacer le contenu"),
                edition,
                Some(K::new(M::NONE, Key::Delete)),
                false,
            ),
            (
                A::SelectAll,
                n_("Tout sélectionner"),
                edition,
                Some(K::new(cmd, Key::A)),
                false,
            ),
            (
                A::FillDown,
                n_("Recopier vers le bas"),
                edition,
                Some(K::new(cmd, Key::D)),
                false,
            ),
            (A::FillRight, n_("Recopier à droite"), edition, None, false),
            (
                A::FreezeRow,
                n_("Figer la première ligne"),
                affichage,
                None,
                false,
            ),
            (
                A::FreezeCol,
                n_("Figer la première colonne"),
                affichage,
                None,
                false,
            ),
            (
                A::FreezeHere,
                n_("Figer jusqu'à la cellule active"),
                affichage,
                None,
                false,
            ),
            (
                A::Unfreeze,
                n_("Libérer les volets"),
                affichage,
                None,
                false,
            ),
            (A::InsertRow, n_("Ligne au-dessus"), insertion, None, false),
            (A::InsertCol, n_("Colonne à gauche"), insertion, None, false),
            (
                A::DeleteRow,
                n_("Supprimer la ligne"),
                insertion,
                None,
                false,
            ),
            (
                A::DeleteCol,
                n_("Supprimer la colonne"),
                insertion,
                None,
                false,
            ),
            (A::NewSheet, n_("Feuille"), insertion, None, false),
            (
                A::Chart,
                n_("Graphique de la sélection"),
                insertion,
                None,
                false,
            ),
            (A::Functions, n_("Fonction…"), insertion, None, false),
            (
                A::Bold,
                n_("Gras"),
                format,
                Some(K::new(cmd, Key::B)),
                false,
            ),
            (
                A::Italic,
                n_("Italique"),
                format,
                Some(K::new(cmd, Key::I)),
                false,
            ),
            (
                A::CondFormat,
                n_("Mise en forme conditionnelle…"),
                format,
                None,
                false,
            ),
            (
                A::SortAsc,
                n_("Trier par ordre croissant"),
                donnees,
                None,
                false,
            ),
            (
                A::SortDesc,
                n_("Trier par ordre décroissant"),
                donnees,
                None,
                false,
            ),
            (
                A::AutoSum,
                n_("Somme automatique"),
                donnees,
                Some(K::new(cmd_shift, Key::T)),
                true,
            ),
            (A::Functions, n_("Liste des fonctions"), aide, None, false),
            (
                A::FlashFill,
                n_("Remplissage instantané"),
                edition,
                Some(K::new(cmd, Key::E)),
                false,
            ),
            (
                A::PasteSpecial,
                n_("Collage spécial…"),
                edition,
                Some(K::new(cmd_shift, Key::V)),
                false,
            ),
            (
                A::FormulaWizard,
                n_("Assistant de formule…"),
                insertion,
                Some(K::new(M::SHIFT, Key::F3)),
                false,
            ),
            (
                A::FormatAsTable,
                n_("Mettre sous forme de tableau"),
                format,
                None,
                false,
            ),
            (
                A::ExplainFormulas,
                n_("Formules en clair (info-bulle)"),
                affichage,
                None,
                false,
            ),
            (
                A::RelectureDiscrete,
                n_("Le classeur se relit tout seul"),
                affichage,
                None,
                false,
            ),
            (
                A::TotalSuitListe,
                n_("Le total suit la liste"),
                affichage,
                None,
                false,
            ),
            (
                A::ColonnePresente,
                n_("La colonne se présente"),
                affichage,
                None,
                false,
            ),
            (
                A::TableauComplete,
                n_("Le tableau se complète"),
                affichage,
                None,
                false,
            ),
            (
                A::AutoFilter,
                n_("Filtre automatique"),
                donnees,
                Some(K::new(cmd_shift, Key::L)),
                false,
            ),
            (
                A::QuickAnalysis,
                n_("Analyse rapide…"),
                donnees,
                Some(K::new(M::CTRL, Key::Q)),
                false,
            ),
            (
                A::AskQuestion,
                n_("Poser une question…"),
                donnees,
                Some(K::new(cmd_shift, Key::Q)),
                false,
            ),
            (
                A::RecentQuestions,
                n_("Questions fréquentes…"),
                donnees,
                None,
                false,
            ),
            (A::Relire, n_("Relire le classeur…"), donnees, None, false),
            (
                A::Pourquoi,
                n_("Pourquoi cette valeur a changé ?…"),
                donnees,
                None,
                false,
            ),
            (
                A::QuiDepend,
                n_("Qui dépend de moi ?…"),
                donnees,
                None,
                false,
            ),
            (
                A::GardeFou,
                n_("Garde-fou sur la cellule…"),
                donnees,
                None,
                false,
            ),
            (
                A::GardesDevines,
                n_("Garde-fous suggérés…"),
                donnees,
                None,
                false,
            ),
            (
                A::NouveauRepere,
                n_("Repartir d'ici (oublier les changements)"),
                donnees,
                None,
                false,
            ),
            (
                A::NewFromTemplate,
                n_("Nouveau depuis un modèle…"),
                fichier,
                None,
                false,
            ),
            (
                A::ImportBank,
                n_("Importer un relevé bancaire…"),
                fichier,
                None,
                false,
            ),
            (
                A::Pivot,
                n_("Tableau croisé dynamique…"),
                donnees,
                None,
                false,
            ),
            (
                A::RefreshPivots,
                n_("Actualiser les tableaux croisés"),
                donnees,
                None,
                false,
            ),
            (A::Gantt, n_("Planning de Gantt"), donnees, None, false),
            (A::GoalSeek, n_("Valeur cible…"), donnees, None, false),
            (A::Solver, n_("Solveur…"), donnees, None, false),
            (
                A::ForecastSheet,
                n_("Feuille de prévision…"),
                donnees,
                None,
                false,
            ),
            (
                A::Anomalies,
                n_("Anomalies et doublons…"),
                donnees,
                None,
                false,
            ),
            (
                A::BankRules,
                n_("Règles de catégories…"),
                donnees,
                None,
                false,
            ),
            (
                A::ExchangeRates,
                n_("Taux de change…"),
                donnees,
                None,
                false,
            ),
            (A::WrapText, n_("Renvoyer à la ligne"), format, None, false),
            (
                A::AutoFitRows,
                n_("Hauteur de ligne automatique"),
                format,
                None,
                false,
            ),
        ];
        for (label, nf) in NUMBER_FORMATS {
            v.push((A::Number(nf), label, format, None, false));
        }
        for (i, (name, _)) in FILLS.iter().enumerate() {
            v.push((A::Fill(i), *name, fond, None, false));
        }
        v
    }

    /// Le fichier du classeur ouvert.
    pub fn file_path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    /// Ouvre un classeur (Varium, Excel, OpenDocument, CSV) : glisser-déposer, récents.
    pub fn open_file(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        self.io.open_path(ctx, OpenKind::Workbook, path);
    }

    /// Les valeurs affichées (formatées) de la sélection, ou de la zone utilisée de la
    /// feuille si une seule cellule est sélectionnée ; ligne par ligne.
    pub fn selection_values(&self) -> Vec<Vec<String>> {
        let mut r = self.selection();
        if r.start == r.end {
            let (rows, cols) = self.wb.used_size(self.sheet);
            if rows == 0 || cols == 0 {
                return Vec::new();
            }
            r = Range::new(CellRef::new(0, 0), CellRef::new(rows - 1, cols - 1));
        }
        let rows = (r.end.row - r.start.row + 1).min(2000);
        let cols = (r.end.col - r.start.col + 1).min(100);
        (0..rows)
            .map(|dr| {
                (0..cols)
                    .map(|dc| {
                        self.wb
                            .display(self.sheet, CellRef::new(r.start.row + dr, r.start.col + dc))
                    })
                    .collect()
            })
            .collect()
    }

    /// Le classeur affiché (vignette de l'accueil).
    pub fn workbook(&self) -> &Workbook {
        &self.wb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn explain(wb: &Workbook, f: &str) -> String {
        explain_formula(&wb.formula_tree(0, f).unwrap())
    }

    #[test]
    fn formules_en_clair() {
        let wb = Workbook::new();
        assert_eq!(
            explain(&wb, "=SOMME(B4:B8)*2"),
            "Somme de B4 à B8, multipliée par 2"
        );
        assert_eq!(explain(&wb, "=(A1+B1)*2"), "(A1 plus B1) multiplié par 2");
        assert_eq!(explain(&wb, "=A1-(B1-C1)"), "A1 moins (B1 moins C1)");
        assert_eq!(
            explain(&wb, "=SI(A1>10;\"oui\";\"non\")"),
            "Si A1 est supérieur à 10, alors « oui », sinon « non »"
        );
        assert_eq!(
            explain(&wb, "=MOYENNE(A1;A2;A3)"),
            "Moyenne de A1, A2 et A3"
        );
        assert_eq!(
            explain(&wb, "=RECHERCHEV(A1;B1:C9;2;FAUX)"),
            "Recherche de A1 dans la première colonne de B1 à C9, et valeur de la colonne 2 (correspondance exacte)"
        );
        assert_eq!(
            explain(&wb, "=GAUCHE(A1;3)"),
            "Les 3 premiers caractères de A1"
        );
        assert_eq!(explain(&wb, "=-A1%"), "Moins A1 %");
        assert_eq!(explain(&wb, "=TRUC(1;2)"), "TRUC de 1 et 2");
        assert_eq!(explain(&wb, "=AUJOURDHUI()"), "La date du jour");
        assert_eq!(explain(&wb, "=1,5+A1"), "1,5 plus A1");
    }

    #[test]
    fn erreurs_en_clair() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellRef::new(0, 0), "=10/B4");
        let c = wb.error_cause(0, CellRef::new(0, 0)).unwrap();
        assert_eq!(
            error_text(&c),
            "#DIV/0! : la formule divise par zéro, cellule B4 vide"
        );
    }

    #[test]
    fn aide_a_la_saisie() {
        assert_eq!(trailing_ident("=SOM"), Some("SOM"));
        assert_eq!(trailing_ident("=A1+moy"), Some("moy"));
        assert_eq!(trailing_ident("=A1"), None);
        assert_eq!(trailing_ident("=SOMME(A:B"), None);
        assert_eq!(trailing_ident("=SOMME(A:SOMM"), Some("SOMM"));
        assert_eq!(trailing_ident("=\"so"), None);
        assert_eq!(trailing_ident("SOM"), None);
        assert_eq!(function_matches("som")[0].fr, "SOMME");
        assert!(function_matches("vlo").iter().any(|f| f.fr == "RECHERCHEV"));
        let (f, k) = open_call("=SI(A1>0;SOMME(B1;").unwrap();
        assert_eq!((f.fr, k), ("SOMME", 1));
        assert_eq!(open_call("=SI(A1;2)"), None);
    }

    #[test]
    fn filtres_du_menu() {
        for k in 0..FILTER_KINDS.len() {
            let c = filter_condition(k, "5", "9");
            if let Some(c) = &c {
                assert_eq!(filter_kind(Some(c)).0, k);
            }
        }
        assert!(filter_condition(0, "x", "").is_none());
    }

    #[test]
    fn graphiques_enregistres_et_textes() {
        for k in ChartKind::ALL {
            assert_eq!(ChartKind::from_key(k.key()), k);
        }
        assert_eq!(ChartKind::from_key("inconnu"), ChartKind::Barres);
        assert_eq!(decode_text(b"caf\xe9 \x80".to_vec()), "café €");
        assert_eq!(decode_text("déjà".as_bytes().to_vec()), "déjà");
        // Toutes les actions du Classeur sont dans la palette.
        let entries = CalcApp::palette_entries();
        for a in [
            CalcAction::Pivot,
            CalcAction::RefreshPivots,
            CalcAction::RecentQuestions,
            CalcAction::NewFromTemplate,
            CalcAction::ImportBank,
            CalcAction::BankRules,
            CalcAction::Gantt,
            CalcAction::ExchangeRates,
            CalcAction::WrapText,
            CalcAction::AutoFitRows,
            CalcAction::GoalSeek,
            CalcAction::Solver,
            CalcAction::ForecastSheet,
            CalcAction::Anomalies,
        ] {
            assert!(entries.iter().any(|e| e.0 == a), "{a:?}");
        }
    }

    #[test]
    fn graphique_d_une_feuille_de_prevision() {
        // La chronologie (1, 2, 3…) sert d'étiquettes, pas de série.
        let mut wb = Workbook::new();
        for (i, v) in [10, 12, 14, 13, 15, 17, 16, 18, 20, 19, 21, 23]
            .iter()
            .enumerate()
        {
            wb.set_input(0, CellRef::new(i as u32, 0), &v.to_string());
        }
        let r = Range::new(CellRef::new(0, 0), CellRef::new(11, 0));
        let rep = wb
            .forecast_sheet(0, r, &varium_calc::ForecastOptions::default())
            .unwrap();
        let (s, t) = (rep.sheet.unwrap(), rep.table.unwrap());
        let d = chart_data(&wb, s, t);
        assert_eq!(
            d.series.len(),
            4,
            "{:?}",
            d.series.iter().map(|s| &s.0).collect::<Vec<_>>()
        );
        assert_eq!(d.labels.first().map(String::as_str), Some("1"));
        // Un tableau de nombres sans titre garde toutes ses colonnes en séries.
        let mut wb = Workbook::new();
        for row in 0..4u32 {
            for col in 0..3u32 {
                wb.set_input(0, CellRef::new(row, col), &(row + col).to_string());
            }
        }
        let d = chart_data(&wb, 0, Range::new(CellRef::new(0, 0), CellRef::new(3, 2)));
        assert_eq!(d.series.len(), 3);
    }

    #[test]
    fn questions_frequentes() {
        let mut app = CalcApp::new(None);
        for q in ["total par mois", "top 5", "Total par mois", "  "] {
            app.remember_question(q);
        }
        assert_eq!(app.recent_questions(), ["total par mois", "top 5"]);
        assert_eq!(app.questions[0].1, 2);
        for i in 0..40 {
            app.remember_question(&format!("question {i}"));
        }
        assert_eq!(app.questions.len(), MAX_QUESTIONS);
        assert_eq!(app.questions[0].0, "total par mois");
    }
}
