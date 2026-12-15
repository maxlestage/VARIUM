//! Moteur de classeur de Varium : cellules, formules, fonctions, exports
//! XLSX, ODS, CSV et JSON.
//!
//! # Saisie
//!
//! Une saisie qui commence par `=` est une formule. Sinon, les nombres sont
//! reconnus à la française ou à l'anglaise (`12`, `1 234,5`, `12.5`), comme les
//! pourcentages (`12,5 %` → 0,125, la cellule prend le format pourcentage si
//! elle n'en avait pas), les montants (`12,50 €`), les dates (`15/03/2026`,
//! `2026-03-15`) et les valeurs logiques (`VRAI`, `FAUX`). Tout le reste est du
//! texte ; une apostrophe en tête (`'12`) force le texte.
//!
//! # Formules
//!
//! Le langage est celui de LibreOffice Calc en français :
//!
//! - nombres avec `,` ou `.` comme séparateur décimal ;
//! - **arguments séparés uniquement par `;`** (la virgule est décimale :
//!   `=SOMME(1,5;2)` vaut 3,5) ;
//! - opérateurs `+ - * / ^`, `-` unaire, `%` postfixé, `&` (concaténation),
//!   comparaisons `= <> < > <= >=`, parenthèses ;
//! - textes entre guillemets (`""` pour un guillemet) ;
//! - références `A1`, `$A$1`, `A$1`, plages `A1:B5`, autres feuilles
//!   `Feuille2!A1`, `'Feuille 2'!A1:B2` (ou `Feuille2.A1` à la LibreOffice) ;
//! - fonctions en français ou en anglais, sans tenir compte de la casse ni des
//!   accents (voir [`functions`]).
//!
//! Le calcul suit les dépendances (une formule est évaluée après les cellules
//! qu'elle utilise) et repère les références circulaires (`#CIRC!`). Les
//! erreurs se propagent : `#DIV/0!`, `#VALEUR!`, `#REF!`, `#NOM?`, `#N/A`,
//! `#NOMBRE!`. Les formules sont limitées à 8 192 caractères et 64 niveaux
//! d'imbrication : aucune saisie ne peut faire planter le moteur.
//!
//! # Mise en forme conditionnelle, volets figés, imports
//!
//! Chaque feuille porte ses règles de mise en forme conditionnelle
//! ([`CondFormat`] : comparaisons, texte, vide, erreur, N premiers, moyenne,
//! échelles de couleurs, barres de données ; voir [`CondFormatter`] pour
//! l'ordre d'application) et ses volets figés (`frozen_rows`,
//! `frozen_cols`). Les deux sont enregistrés en JSON et exportés en XLSX et
//! ODS. [`Workbook::from_xlsx`] et [`Workbook::from_ods`] relisent ces
//! formats (valeurs, formules traduites, formats, largeurs, règles, volets) ;
//! un fichier abîmé donne une erreur en français.
//!
//! # Outils
//!
//! Tableaux croisés dynamiques ([`PivotTable`]), questions en langage simple
//! avec périodes, classements et comparaisons ([`Workbook::ask_in`]),
//! modèles prêts à l'emploi ([`templates`], [`Workbook::from_template`]),
//! import de relevés bancaires ([`Workbook::import_bank_statement`]),
//! plannings de Gantt ([`Workbook::make_gantt`]), conversions d'unités et de
//! monnaies (`CONVERTIR`, `DEVISE`, [`RatesTable`]), Valeur cible et Solveur
//! ([`Workbook::goal_seek`], [`Workbook::solve`]), prévisions
//! (`PREVISION.LINEAIRE`, `TENDANCE`, `CROISSANCE`, `DROITEREG`,
//! `PREVISION.ETS`, [`Workbook::forecast_sheet`]), anomalies et doublons
//! ([`Workbook::detect_anomalies`], [`Workbook::find_duplicates`]). Les libellés écrits et
//! les messages du moteur existent dans les six langues de l'interface
//! ([`loc`], [`message_in`]).
//!
//! Les dates sont des numéros de série comptés depuis le 30/12/1899, comme
//! dans les tableurs.

mod analysis;
mod anomalies;
mod bank;
mod complete;
mod cond;
mod convert;
mod csv;
mod decale;
mod deviner;
mod eval;
mod explain;
mod feuille_prevision;
mod filter;
mod flash;
mod format;
mod functions;
mod gantt;
mod garde;
mod i18n;
mod impact;
mod import;
mod lexer;
mod nomme;
mod numero;
mod ods;
mod ods_read;
mod optim;
mod parser;
mod paste;
mod pivot;
mod pourquoi;
mod presente;
mod prevision;
mod question;
mod refs;
mod relecture;
mod rewrite;
mod sample;
mod solveur;
mod suit;
mod templates;
mod value;
mod workbook;
mod xlsx;
mod xlsx_read;
mod xml;
mod xmltree;

pub use analysis::{DataShape, QuickFormat, QuickTotal};
pub use anomalies::{Anomaly, AnomalyKind, DuplicateGroup, MAX_ANOMALIES, MAX_ANOMALY_ROWS};
pub use bank::{
    BankImport, CATEGORIES, CategoryRule, Transaction, categorize, default_rules, parse_statement,
};
pub use complete::{LIGNES_MIN_TOTAL, TableauComplete, TotalColonne};
pub use cond::{CompareOp, CondFormat, CondFormatter, CondPaint, CondRule, CondStyle};
pub use convert::{ECB_DAILY_URL, Quantity, RatesTable, convert, parse_ecb_xml, unit_quantity};
pub use decale::TotalDecale;
pub use deviner::{GardeSuggere, MAX_DEVINES, RaisonGarde};
pub use explain::{BinOp, ErrorCause, FormulaNode};
pub use feuille_prevision::{
    ForecastError, ForecastOptions, ForecastReport, ForecastRow, MAX_FORECAST_HORIZON,
};
pub use filter::{AutoFilter, ColumnFilter, FilterCondition};
pub use flash::{FlashProgram, autocomplete, flash_fill};
pub use format::{
    CellFormat, HAlign, NBSP, NumberFormat, THOUSANDS_SEP, date_serial, format_general,
    format_number, format_value, parse_number, serial_to_ymd, today_serial,
};
pub use functions::{FunctionCategory, FunctionInfo, function_info, functions};
pub use gantt::{GanttColumns, GanttError, GanttTask};
pub use garde::{AlerteGarde, GardeFou, MAX_GARDES, RegleGarde};
pub use i18n::{loc, message_in, month_name};
pub use impact::{Dependant, Impact, MAX_DEPENDANTS};
pub use nomme::{GenreSuite, LigneSuite, SuiteDuTotal};
pub use numero::{
    CelluleNumero, MAX_REGISTRE, NumeroEnregistre, PropositionNumero, RegistreFactures,
    numero_suivant, serie,
};
pub use parser::check_formula;
pub use paste::{PasteOptions, PasteSource, PasteWhat, parse_table, smart_input};
pub use pivot::{
    PivotAgg, PivotCell, PivotError, PivotField, PivotFilter, PivotGroup, PivotTable, PivotValue,
};
pub use pourquoi::{
    Explication, MAX_PARCOURS, MAX_SOURCES, NatureChangement, Repere, SourceChangee,
};
pub use presente::{CalculPresente, ColonnePresentee, FormatPresente, MARGE_PRESENTEE};
pub use prevision::{Ets, PrevErreur, Regression, detect_season, linest};
pub use question::{Answer, MAX_GROUPS, Operation, Period, QuestionError};
pub use refs::{CellRef, MAX_COLS, MAX_ROWS, Range, col_index, col_name, quote_sheet_name};
pub use relecture::{CelluleSignalee, MAX_REMARQUES, Remarque, SEUIL_RELECTURE_DISCRETE};
pub use rewrite::{shift_formula, translate_to_english};
pub use solveur::{
    ConstraintKind, ConstraintRhs, ConstraintSensitivity, GoalSeek, GoalSeekError,
    MAX_SOLVER_CONSTRAINTS, MAX_SOLVER_VARIABLES, Sensitivity, SolverConstraint, SolverGoal,
    SolverMethod, SolverModel, SolverResult, SolverStatus, VariableSensitivity,
};
pub use suit::{PlaceOubli, TotalIncomplet, TotalProlonge, saisie_numerique};
pub use templates::{TemplateInfo, templates};
pub use value::{CalcError, Value};
pub use varium_core::Lang;
pub use workbook::{
    Cell, Clip, ClipCell, DEFAULT_COL_WIDTH, DEFAULT_ROW_HEIGHT, MAX_SHEET_NAME, Sheet, SheetChart,
    Workbook,
};
