//! Fonctions de prévision : mêmes résultats qu'Excel sur les exemples de son aide.

use varium_calc::{CalcError, CellRef, Value, Workbook};

fn at(name: &str) -> CellRef {
    CellRef::parse(name).unwrap()
}

fn n(wb: &Workbook, c: &str) -> f64 {
    match wb.value(0, at(c)) {
        Value::Number(x) => x,
        v => panic!("{c} : {v:?} ({})", wb.input(0, at(c))),
    }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + b.abs())
}

#[test]
fn prevision_lineaire_comme_excel() {
    let mut wb = Workbook::new();
    for (i, (y, x)) in [(6, 20), (7, 28), (9, 31), (15, 38), (21, 40)]
        .iter()
        .enumerate()
    {
        wb.set_input(0, CellRef::new(i as u32, 0), &y.to_string());
        wb.set_input(0, CellRef::new(i as u32, 1), &x.to_string());
    }
    wb.set_input(0, at("D1"), "=PREVISION.LINEAIRE(30;A1:A5;B1:B5)");
    wb.set_input(0, at("D2"), "=FORECAST(30;A1:A5;B1:B5)");
    wb.set_input(0, at("D3"), "=forecast.linear(30;A1:A5;B1:B4)");
    wb.set_input(0, at("D4"), "=PREVISION.LINEAIRE(30;A1:A5;C1:C5)");
    assert!(close(n(&wb, "D1"), 10.607253, 1e-7));
    assert!(close(n(&wb, "D2"), 10.607253, 1e-7));
    assert_eq!(wb.value(0, at("D3")), Value::Error(CalcError::NA));
    assert_eq!(wb.value(0, at("D4")), Value::Error(CalcError::NA));
}

#[test]
fn tendance_croissance_droitereg_comme_excel() {
    let mut wb = Workbook::new();
    let couts = [
        133890, 135000, 135790, 137300, 138130, 139100, 139900, 141120, 141890, 143230, 144000,
        145290,
    ];
    for (i, c) in couts.iter().enumerate() {
        wb.set_input(0, CellRef::new(i as u32, 0), &(i + 1).to_string());
        wb.set_input(0, CellRef::new(i as u32, 1), &c.to_string());
    }
    wb.set_input(0, at("D1"), "=TENDANCE(B1:B12;A1:A12)");
    wb.set_input(0, at("D2"), "=TENDANCE(B1:B12;A1:A12;13)");
    wb.set_input(
        0,
        at("D3"),
        "=INDEX(TREND(B1:B12;A1:A12;{13});1;1)"
            .replace("{13}", "17")
            .as_str(),
    );
    wb.set_input(0, at("D4"), "=INDEX(DROITEREG(B1:B12;A1:A12);1;2)");
    wb.set_input(0, at("D5"), "=DROITEREG(B1:B12;A1:A12)");
    wb.set_input(
        0,
        at("D6"),
        "=INDEX(DROITEREG(B1:B12;A1:A12;VRAI;VRAI);3;1)",
    );
    wb.set_input(
        0,
        at("D7"),
        "=INDEX(DROITEREG(B1:B12;A1:A12;VRAI;VRAI);3;2)",
    );
    wb.set_input(0, at("D8"), "=SOMME(TENDANCE(B1:B12))");
    assert!(close(n(&wb, "D1"), 133953.3333333, 1e-9));
    assert!(close(n(&wb, "D2"), 146171.5151515, 1e-9));
    assert!(close(n(&wb, "D3"), 150244.2424242, 1e-9));
    let pente = n(&wb, "D5");
    let ordonnee = n(&wb, "D4");
    assert!(close(ordonnee + 13.0 * pente, 146171.5151515, 1e-9));
    assert!(n(&wb, "D6") > 0.99 && n(&wb, "D6") <= 1.0);
    assert!(n(&wb, "D7") > 0.0);
    assert!(close(n(&wb, "D8"), couts.iter().sum::<i32>() as f64, 1e-9));
    assert_eq!(wb.value(0, at("D9")), Value::Empty);

    // CROISSANCE : exemple de l'aide (unités vendues).
    let mut wb = Workbook::new();
    for (i, u) in [33100, 47300, 69000, 102000, 150000, 220000]
        .iter()
        .enumerate()
    {
        wb.set_input(0, CellRef::new(i as u32, 0), &(11 + i).to_string());
        wb.set_input(0, CellRef::new(i as u32, 1), &u.to_string());
    }
    wb.set_input(0, at("A8"), "17");
    wb.set_input(0, at("A9"), "18");
    wb.set_input(0, at("D1"), "=CROISSANCE(B1:B6;A1:A6)");
    wb.set_input(0, at("D2"), "=INDEX(GROWTH(B1:B6;A1:A6;A8:A9);2;1)");
    wb.set_input(0, at("D3"), "=CROISSANCE(B1:B6;A1:A6;A8)");
    wb.set_input(0, at("D4"), "=CROISSANCE(A1:A6-20;A1:A6)");
    assert!(close(n(&wb, "D1"), 32618.20377, 1e-9));
    assert!(close(n(&wb, "D2"), 468536.0542, 1e-9));
    assert!(close(n(&wb, "D3"), 320196.7184, 1e-9));
    assert!(wb.value(0, at("D4")).is_error());
}

#[test]
fn regression_multiple_et_erreurs() {
    let mut wb = Workbook::new();
    // y = 2·x1 − 3·x2 + 5, exactement.
    for i in 0..8u32 {
        let x1 = f64::from(i);
        let x2 = f64::from((i * 7) % 5);
        wb.set_input(0, CellRef::new(i, 0), &x1.to_string());
        wb.set_input(0, CellRef::new(i, 1), &x2.to_string());
        wb.set_input(
            0,
            CellRef::new(i, 2),
            &(2.0 * x1 - 3.0 * x2 + 5.0).to_string(),
        );
    }
    wb.set_input(0, at("E1"), "=INDEX(DROITEREG(C1:C8;A1:B8);1;1)");
    wb.set_input(0, at("E2"), "=INDEX(DROITEREG(C1:C8;A1:B8);1;2)");
    wb.set_input(0, at("E3"), "=INDEX(DROITEREG(C1:C8;A1:B8);1;3)");
    wb.set_input(0, at("E4"), "=INDEX(DROITEREG(C1:C8;A1:B8);1;4)");
    wb.set_input(0, at("E5"), "=DROITEREG(C1:C8;A1:A3)");
    wb.set_input(0, at("E6"), "=DROITEREG(C1:C8;\"texte\")");
    wb.set_input(0, at("E7"), "=TENDANCE(C1:C8;A1:B8;A1:B1)");
    assert!(close(n(&wb, "E1"), -3.0, 1e-9));
    assert!(close(n(&wb, "E2"), 2.0, 1e-9));
    assert!(close(n(&wb, "E3"), 5.0, 1e-9));
    assert_eq!(wb.value(0, at("E4")), Value::Error(CalcError::Ref));
    assert_eq!(wb.value(0, at("E5")), Value::Error(CalcError::Ref));
    assert_eq!(wb.value(0, at("E6")), Value::Error(CalcError::Value));
    assert!(close(n(&wb, "E7"), 5.0, 1e-9));
}

#[test]
fn lissage_exponentiel() {
    let mut wb = Workbook::new();
    let motif = [12.0, -4.0, 6.0, -14.0];
    for t in 0..20u32 {
        wb.set_input(0, CellRef::new(t, 0), &format!("{:02}/01/2026", t + 1));
        let v = 200.0 + 3.0 * f64::from(t) + motif[t as usize % 4];
        wb.set_input(0, CellRef::new(t, 1), &v.to_string());
    }
    wb.set_input(0, at("D1"), "=PREVISION.ETS(A20+3;B1:B20;A1:A20)");
    wb.set_input(0, at("D2"), "=FORECAST.ETS(A20+3;B1:B20;A1:A20;4)");
    wb.set_input(
        0,
        at("D3"),
        "=PREVISION.ETS.CARACTERISTIQUESAISONNIERE(B1:B20;A1:A20)",
    );
    wb.set_input(0, at("D4"), "=PREVISION.ETS.CONFINT(A20+3;B1:B20;A1:A20)");
    wb.set_input(0, at("D5"), "=PREVISION.ETS(A1;B1:B20;A1:A20)");
    wb.set_input(0, at("D6"), "=PREVISION.ETS(A20+1;B1:B20;A1:A19)");
    wb.set_input(
        0,
        at("D7"),
        "=PREVISION.ETS.CONFINT(A20+1;B1:B20;A1:A20;1,5)",
    );
    wb.set_input(0, at("D8"), "=FORECAST.ETS.SEASONALITY(A1:A20;A1:A20)");
    let attendu = 200.0 + 3.0 * 22.0 + motif[22 % 4];
    assert!(close(n(&wb, "D1"), attendu, 1e-6), "{}", n(&wb, "D1"));
    assert!(close(n(&wb, "D2"), attendu, 1e-6));
    assert_eq!(n(&wb, "D3"), 4.0);
    assert!(n(&wb, "D4") >= 0.0 && n(&wb, "D4") < 0.01);
    assert_eq!(wb.value(0, at("D5")), Value::Error(CalcError::Num));
    assert_eq!(wb.value(0, at("D6")), Value::Error(CalcError::NA));
    assert_eq!(wb.value(0, at("D7")), Value::Error(CalcError::Num));
    assert_eq!(n(&wb, "D8"), 0.0);
}

#[test]
fn noms_xlsx_et_ods() {
    let mut wb = Workbook::new();
    for i in 0..5u32 {
        wb.set_input(0, CellRef::new(i, 0), &(i + 1).to_string());
        wb.set_input(0, CellRef::new(i, 1), &(2 * i + 1).to_string());
    }
    wb.set_input(0, at("C1"), "=PREVISION.LINEAIRE(6;B1:B5;A1:A5)");
    wb.set_input(0, at("C2"), "=PREVISION.ETS(6;B1:B5;A1:A5)");
    let x = wb.to_xlsx();
    let s = varium_core::zip::ZipReader::new(&x)
        .unwrap()
        .text("xl/worksheets/sheet1.xml")
        .unwrap();
    assert!(s.contains("_xlfn.FORECAST.LINEAR"), "{s}");
    assert!(s.contains("_xlfn.FORECAST.ETS"), "{s}");
    let relu = Workbook::from_xlsx("t", &x).unwrap();
    assert_eq!(relu.value(0, at("C1")), Value::Number(11.0));
    assert!(close(
        relu.value(0, at("C2")).as_number().unwrap(),
        11.0,
        1e-6
    ));
    let relu = Workbook::from_ods("t", &wb.to_ods()).unwrap();
    assert_eq!(relu.value(0, at("C1")), Value::Number(11.0));
}
