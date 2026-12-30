#![cfg(feature = "localization")]

use std::sync::OnceLock;

use unitsml_rs::localization::{identity, Localization};
use unitsml_rs::{rational, UnitTerm};

fn localization() -> &'static Localization {
    static SHARED: OnceLock<Localization> = OnceLock::new();
    SHARED.get_or_init(Localization::new)
}

fn term(unit: &str, prefix: Option<&str>) -> UnitTerm {
    UnitTerm {
        unit: unit.to_string(),
        prefix: prefix.map(str::to_owned),
        power: rational("1").unwrap(),
    }
}

#[test]
fn adapts_unitsdb_identities_without_source_ids() {
    let kilometer = identity(&term("m", Some("k"))).unwrap();
    assert_eq!(kilometer.unit, "u:meter");
    assert_eq!(kilometer.prefix.as_deref(), Some("p:kilo"));
    assert_eq!(kilometer.power, "1");

    let second = identity(&term("u:second", None)).unwrap();
    assert_eq!(second.unit, "u:second");
    assert_eq!(second.prefix, None);
}

#[test]
fn renders_localized_forms_through_the_model() {
    let localization = localization();
    assert_eq!(
        localization
            .format(&term("m", Some("c")), "2", "other", "en", "long", &[], None)
            .unwrap(),
        "2 centimeters"
    );
    assert_eq!(
        localization
            .display_name(&term("m", Some("k")), "en", "long", &[], None)
            .unwrap(),
        "kilometers"
    );
}

#[test]
fn renders_localized_expressions() {
    let localization = localization();
    let mut second = term("s", None);
    second.power = rational("-1").unwrap();
    let terms = [term("m", Some("k")), second];
    assert_eq!(
        localization
            .format_expression(&terms, Some("30.2"), "en", "long", &Default::default())
            .unwrap(),
        "30.2 kilometers per second"
    );
}
