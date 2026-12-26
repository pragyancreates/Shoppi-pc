use super::{Item, Result};
use super::super::onboarding::state_code;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct DraftLine {
    pub product: Item,
    pub units: i64,
    pub discount: Option<i64>,
    pub note: String,
    pub serials: Vec<String>,
}

#[derive(Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Totals {
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
    pub grand: i64,
}

pub fn quote(lines: &[DraftLine], store: &str, buyer: &str, place: &str, counter: bool) -> Result<Totals> {
    Ok(Totals::default())
}

#[test]
fn inclusive_after_discount_and_supply_precedence() -> Result<()> {
    for rate in [0,5,12,18,28] {
        let lines = [DraftLine {
            product: Item { price: (100+rate)*200, gst: rate*100, ..Item::default() },
            units: 2, discount: Some(5000), note: String::new(), serials: vec![],
        }];
        let local = Totals { taxable: 20000, cgst: rate*100, sgst: rate*100, igst: 0, grand: 20000+rate*200 };
        let remote = Totals { cgst: 0, sgst: 0, igst: rate*200, ..local };
        assert_eq!(quote(&lines,"18","","",false)?, local);
        assert_eq!(quote(&lines,"18","Delhi","",false)?, remote);
        assert_eq!(quote(&lines,"18","07","Assam",false)?, local);
        assert_eq!(quote(&lines,"18","07","07",true)?, local);
        assert!(quote(&lines,"","07","",false).is_err());
        assert!(quote(&lines,"18","","??",false).is_err());
    }
    Ok(())
}
