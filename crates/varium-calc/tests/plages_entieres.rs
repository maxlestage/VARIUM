//! Colonnes et lignes entières dans les formules : `A:A`, `$B:$C`, `1:1`,
//! `'Feuille 2'!C:C` — calcul, recopie, insertions, renommage et fichiers.

use varium_calc::{
    CalcError, CellRef, Range, Value, Workbook, shift_formula, translate_to_english,
};

fn at(name: &str) -> CellRef {
    CellRef::parse(name).expect("référence valide")
}

fn n(wb: &Workbook, sheet: usize, c: &str) -> f64 {
    match wb.value(sheet, at(c)) {
        Value::Number(x) => x,
        other => panic!("{c} : nombre attendu, obtenu {other:?}"),
    }
}

fn classeur() -> Workbook {
    let mut wb = Workbook::new();
    for (c, v) in [
        ("A1", "Montant"),
        ("A2", "10"),
        ("A3", "20"),
        ("A4", "30"),
        ("B2", "Pomme"),
        ("B3", "Poire"),
        ("B4", "Pomme"),
        ("C1", "1"),
        ("D1", "2"),
        ("E1", "3"),
    ] {
        wb.set_input(0, at(c), v);
    }
    wb
}

#[test]
fn calcul_sur_colonnes_et_lignes_entieres() {
    let mut wb = classeur();
    wb.set_input(0, at("H1"), "=somme(a:a)");
    assert_eq!(wb.input(0, at("H1")), "=SOMME(A:A)");
    assert_eq!(n(&wb, 0, "H1"), 60.0);
    wb.set_input(0, at("H2"), "=SOMME.SI(B:B;\"Pomme\";A:A)");
    assert_eq!(n(&wb, 0, "H2"), 40.0);
    wb.set_input(0, at("H3"), "=NB(A:A)+NBVAL($B:$B)");
    assert_eq!(n(&wb, 0, "H3"), 6.0);
    wb.set_input(0, at("H4"), "=RECHERCHEV(\"Poire\";B:C;1;0)");
    assert_eq!(wb.value(0, at("H4")), Value::Text("Poire".into()));
    wb.set_input(0, at("H5"), "=EQUIV(30;A:A;0)");
    assert_eq!(n(&wb, 0, "H5"), 4.0);
    wb.set_input(0, at("H6"), "=INDEX(A:B;3;1)");
    assert_eq!(n(&wb, 0, "H6"), 20.0);
    wb.set_input(0, at("J20"), "=SOMME(1:1)");
    assert_eq!(n(&wb, 0, "J20"), 6.0 + 60.0); // H1 est sur la ligne 1
    wb.set_input(0, at("J21"), "=MAX(A:A)");
    assert_eq!(n(&wb, 0, "J21"), 30.0);

    // Une nouvelle valeur plus bas dans la colonne est prise en compte.
    wb.set_input(0, at("A5000"), "1000");
    assert_eq!(n(&wb, 0, "H1"), 1060.0);
    assert_eq!(n(&wb, 0, "J21"), 1000.0);

    // Une formule qui se compte elle-même : référence circulaire, comme ailleurs.
    wb.set_input(0, at("A6"), "=SOMME(A:A)");
    assert_eq!(wb.value(0, at("A6")), Value::Error(CalcError::Circular));
}

#[test]
fn autres_feuilles_et_renommage() {
    let mut wb = classeur();
    let f2 = wb.add_sheet();
    wb.set_input(f2, at("A1"), "=SOMME('Feuille 1'!A:A)");
    assert_eq!(n(&wb, f2, "A1"), 60.0);
    wb.set_input(f2, at("A2"), "=SOMME('Feuille 1'!$1:$1)");
    assert_eq!(n(&wb, f2, "A2"), 6.0);
    assert!(wb.rename_sheet(0, "Ventes"));
    assert_eq!(wb.input(f2, at("A1")), "=SOMME(Ventes!A:A)");
    assert_eq!(wb.input(f2, at("A2")), "=SOMME(Ventes!$1:$1)");
    assert_eq!(n(&wb, f2, "A1"), 60.0);
    wb.set_input(f2, at("A3"), "=SOMME(Inconnue!A:A)");
    assert_eq!(wb.value(f2, at("A3")), Value::Error(CalcError::Ref));
}

#[test]
fn recopie_et_insertions() {
    // Recopier vers le bas ne déplace pas une colonne entière ; vers la droite, si.
    assert_eq!(shift_formula("=SOMME(A:A)", 5, 0), "=SOMME(A:A)");
    assert_eq!(shift_formula("=SOMME(A:B)", 0, 2), "=SOMME(C:D)");
    assert_eq!(shift_formula("=SOMME($A:A)", 0, 1), "=SOMME($A:B)");
    assert_eq!(shift_formula("=SOMME(2:3)", 0, 4), "=SOMME(2:3)");
    assert_eq!(shift_formula("=SOMME(2:3)", 1, 0), "=SOMME(3:4)");
    assert_eq!(shift_formula("=SOMME(A:A)", 0, -1), "=SOMME(#REF!)");

    let mut wb = classeur();
    wb.set_input(0, at("H10"), "=SOMME(A:A)");
    wb.set_input(0, at("H11"), "=SOMME(1:1)");
    wb.insert_rows(0, 0, 2);
    assert_eq!(wb.input(0, at("H12")), "=SOMME(A:A)");
    assert_eq!(wb.input(0, at("H13")), "=SOMME(3:3)");
    assert_eq!(n(&wb, 0, "H12"), 60.0);
    assert_eq!(n(&wb, 0, "H13"), 6.0);
    wb.insert_cols(0, 0, 1);
    assert_eq!(wb.input(0, at("I12")), "=SOMME(B:B)");
    assert_eq!(wb.input(0, at("I13")), "=SOMME(3:3)");
    assert_eq!(n(&wb, 0, "I12"), 60.0);
    wb.delete_rows(0, 0, 2);
    assert_eq!(wb.input(0, at("I10")), "=SOMME(B:B)");
    assert_eq!(wb.input(0, at("I11")), "=SOMME(1:1)");
    wb.delete_cols(0, 1, 1);
    assert_eq!(wb.input(0, at("H10")), "=SOMME(#REF!)");
}

#[test]
fn saisies_voisines_inchangees() {
    let mut wb = Workbook::new();
    wb.set_input(0, at("A1"), "=SOMME(A2:B3)");
    assert_eq!(wb.input(0, at("A1")), "=SOMME(A2:B3)");
    // Formes incomplètes ou mélangées : refusées sans panique.
    for f in [
        "=A:1",
        "=A1:B",
        "=1:A",
        "=SOMME(A:)",
        "=SOMME(:A)",
        "=XFE:XFE",
        "=0:0",
        "=$:$",
    ] {
        wb.set_input(0, at("C1"), f);
        let _ = wb.value(0, at("C1"));
    }
    assert!(Range::parse("A:A").unwrap().is_whole_columns());

    // Fonctions qui manipulent des plages : pas de panique ni de calcul géant.
    let mut wb = classeur();
    let debut = std::time::Instant::now();
    for f in [
        "=DECALER(A:A;1;0)",
        "=DECALER(A:A;-1;0)",
        "=DECALER(1:1;0;1)",
        "=SOMME(DECALER(A:A;0;1))",
        "=TRANSPOSE(A:A)",
        "=A:A+1",
        "=SOMMEPROD(A:A;A:A)",
        "=SOMME(A:A*2)",
        "=NB.VIDE(A:A)",
        "=INDEX(A:A;1048576)",
        "=INDEX(1:1;1;16384)",
        "=SOMME(A:XFD)",
        "=SOMME(1:1048576)",
        "=TRIER(A:A)",
        "=UNIQUE(B:B)",
        "=FILTRE(A:A;A:A>15)",
    ] {
        wb.set_input(0, at("J30"), f);
        let _ = wb.value(0, at("J30"));
    }
    assert!(
        debut.elapsed().as_secs() < 20,
        "trop lent : {:?}",
        debut.elapsed()
    );
    wb.set_input(0, at("J30"), "=NB.VIDE(A:A)");
    assert_eq!(n(&wb, 0, "J30"), 1_048_576.0 - 4.0);
    wb.set_input(0, at("J30"), "=SOMMEPROD(A:A;A:A)");
    assert_eq!(n(&wb, 0, "J30"), 1400.0);
}

#[test]
fn traductions_et_fichiers() {
    assert_eq!(
        translate_to_english("=SOMME.SI(B:B;\"x\";$A:$A)+SOMME(2:2)"),
        "=SUMIF(B:B,\"x\",$A:$A)+SUM(2:2)"
    );
    let mut wb = classeur();
    wb.set_input(0, at("H10"), "=SOMME(A:A)");
    wb.set_input(0, at("H11"), "=SOMME($1:$1)");

    let x = Workbook::from_xlsx("t", &wb.to_xlsx()).expect("XLSX relu");
    assert_eq!(x.input(0, at("H10")), "=SOMME(A:A)");
    assert_eq!(x.input(0, at("H11")), "=SOMME($1:$1)");
    assert_eq!(n(&x, 0, "H10"), 60.0);

    let o = Workbook::from_ods("t", &wb.to_ods()).expect("ODS relu");
    assert_eq!(n(&o, 0, "H10"), 60.0);
    assert_eq!(n(&o, 0, "H11"), 6.0);
}
