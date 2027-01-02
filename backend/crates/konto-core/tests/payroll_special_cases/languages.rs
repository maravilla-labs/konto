use konto_core::services::pdf_payslip::PdfPayslipService;

use crate::books::Books;

#[tokio::test]
async fn payslips_are_in_the_language_of_the_employee_or_the_company() {
    let books = Books::new().await;
    let more = "employment_start = '2027-04-16', annual_salary_13th = 1, is_quellensteuer = 1, \
                quellensteuer_rate = 10, has_children = 1, number_of_children = 1, child_allowance_amount = 200";
    for person in ["de", "en", "fr", "it", "company"] {
        books.person(person, "1980-01-01", "6000", more).await;
        if person != "company" {
            books.set(person, &format!("language = '{person}'")).await;
        }
    }
    books.sql("UPDATE payroll_settings SET thirteenth_payment = 'monthly'").await;
    books.sql("UPDATE company_settings SET ui_language = 'fr'").await;
    let (run, _) = books.calculate(4).await;
    for (person, words) in [
        ("de", ["Lohnabrechnung April 2027", "Total Abzüge", "Monatslohn: 15 von 30 Tagen", "13. Monatslohn", "Quellensteuer (10%) auf CHF 3'350.00"]),
        ("en", ["Payslip April 2027", "Total deductions", "Monthly salary: 15 of 30 days", "13th salary", "Withholding tax (10%) on CHF 3'350.00"]),
        ("fr", ["Décompte de salaire avril 2027", "Total des déductions", "Salaire mensuel : 15 jours sur 30", "13e salaire", "Impôt à la source (10%) sur CHF 3'350.00"]),
        ("it", ["Conteggio dello stipendio aprile 2027", "Totale deduzioni", "Salario mensile: 15 giorni su 30", "13a mensilità", "Imposta alla fonte (10%) su CHF 3'350.00"]),
        ("company", ["Décompte de salaire avril 2027", "Total des déductions", "Salaire mensuel : 15 jours sur 30", "13e salaire", "Impôt à la source (10%) sur CHF 3'350.00"]),
    ] {
        let slip = PdfPayslipService::source(&books.db, &run, person).await.unwrap();
        for word in words {
            assert!(slip.contains(word), "{person}: {word}\n{slip}");
        }
        // Typst would make a list of a leading sign.
        assert!(!slip.contains("[- ") && !slip.contains("[+ "), "{slip}");
        PdfPayslipService::generate(&books.db, &run, person).await.unwrap();
    }
}
