use konto_core::services::lohnausweis_service::LohnausweisService;
use konto_core::services::pdf_lohnausweis::PdfLohnausweisService;

use crate::books::{chf, Books, YEAR};

/// Guide of the ESTV to the salary certificate 2026, no. 15, 41, 42, 47 and 63.
#[tokio::test]
async fn the_certificate_follows_the_guide() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000",
        "has_children = 1, number_of_children = 2, child_allowance_amount = 215, is_quellensteuer = 1, \
         quellensteuer_rate = 10").await;
    let lines = books.months(1..=2).await;
    let c = LohnausweisService::get_for_employee(&books.db, YEAR, "A").await.unwrap();
    assert_eq!(c.total_gross, chf("12860")); // 2 x (6'000 + 2 x 215)
    assert_eq!(c.total_social_deductions, chf("948")); // AHV 636, ALV 132, NBU 180, no KTG
    assert_eq!(c.total_ktg_employee, chf("60"));
    assert_eq!(c.total_net, c.total_gross - c.total_social_deductions - c.total_bvg_employee);
    assert_eq!(c.total_quellensteuer, lines[0].line.quellensteuer + lines[1].line.quellensteuer);
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(json["total_gross"].as_f64(), Some(12860.0));

    let text = PdfLohnausweisService::source(&books.db, YEAR, "A").await.unwrap();
    assert!(text.contains("Im Bruttolohn enthaltene Kinderzulagen: CHF 860.00"), "{text}");
    assert!(text.contains("Krankentaggeldversicherung: CHF 60.00"), "{text}");
    assert!(text.contains("ledig / célibataire"), "{text}");
    assert!(!text.contains("[- "), "{text}");
    assert!(!text.contains("[13.]"), "{text}");
    PdfLohnausweisService::generate(&books.db, YEAR, "A").await.unwrap();
}

/// Guide of the ESTV to the salary certificate 2026, no. 12: to be signed.
#[tokio::test]
async fn one_month_is_named_so_and_the_certificate_is_to_be_signed() {
    let books = Books::new().await;
    books.person("A", "1980-01-01", "6000", "").await;
    books.month(1).await;
    let text = PdfLohnausweisService::source(&books.db, YEAR, "A").await.unwrap();
    assert!(text.contains("(1 Monat)"), "{text}");
    assert!(text.contains("Unterschrift / Signature"), "{text}");
    assert!(!text.contains("ohne Unterschrift"), "{text}");
    let pdf = PdfLohnausweisService::generate(&books.db, YEAR, "A").await.unwrap();
    if let Some(path) = std::env::var_os("KONTO_KEEP_PDF") {
        std::fs::write(path, pdf).unwrap();
    }
}
