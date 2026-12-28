use super::{DENIED, Operation, Result, Session, params};

// Web registry 2533a26: only default-enabled groups, grouped by category.
type Category = (&'static str, &'static str, &'static str);

fn defaults(kind: &str) -> &'static [Category] {
    match kind {
        "electronics" => &[
            ("televisions", "Televisions", "television"),
            ("refrigeration", "Refrigeration", "refrigerator deep_freezer"),
            ("washing-machines", "Washing Machines", "washing_machine"),
            ("air-conditioners", "Air Conditioners", "air_conditioner"),
            ("kitchen-appliances", "Kitchen Appliances",
             "microwave_oven mixer_grinder rice_cooker pressure_cooker induction_cooktop air_fryer gas_stove"),
            ("fans-air-treatment", "Fans & Air", "chimney fan air_cooler air_purifier"),
            ("small-appliances", "Small Appliances",
             "geyser water_purifier electric_iron electric_kettle room_heater vacuum_cleaner"),
            ("power-electrical", "Power & Electrical",
             "stabilizer inverter_ups_battery extension_board cctv_camera fasteners hand_tools power_tools
              switch_socket_mcb wire_cable led_bulb lock_hinge_handle paint_adhesive_tape battery water_pump"),
            ("mobile-computing", "Mobile & Computing",
             "mobile_phone mobile_cover tempered_glass charger_adapter data_cable power_bank smartwatch"),
            ("audio-video", "Audio & Video", "earphones bluetooth_speaker"),
        ],
        "grocery" => &[("grocery-staples", "Grocery & Staples",
            "rice_atta_dal edible_oil_ghee spices_masala sugar_salt_jaggery packaged_snacks
             tea_coffee dairy_bread_eggs personal_care household_cleaning pooja_daily_needs")],
        "pharmacy" => &[("pharmacy-wellness", "Pharmacy & Wellness",
            "tablet_capsule syrup_liquid ointment_cream_drops injection health_supplement first_aid_surgical medical_device")],
        "stationery" => &[("stationery-office", "Stationery & Office",
            "notebook_register pen pencil_eraser_sharpener file_folder paper_ream marker_highlighter art_supplies office_tools")],
        _ => &[],
    }
}

pub(super) fn ensure_catalog(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS categories(slug TEXT PRIMARY KEY, name TEXT NOT NULL) STRICT;
         CREATE TABLE IF NOT EXISTS company_presets(
             preset_key TEXT PRIMARY KEY, category_slug TEXT NOT NULL REFERENCES categories(slug)
         ) STRICT;
         CREATE TABLE IF NOT EXISTS setup_completion(
             id INTEGER PRIMARY KEY CHECK(id=1), completed_at INTEGER NOT NULL
         ) STRICT;
         INSERT INTO categories(slug,name) VALUES('uncategorized','Uncategorized')
             ON CONFLICT(slug) DO NOTHING;"
    )?;
    Ok(())
}

fn initialize(tx: &rusqlite::Transaction<'_>, kind: &str) -> Result<()> {
    ensure_catalog(tx)?;
    let existing: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM company_presets)", [], |r| r.get(0))?;
    if !existing {
        let mut preset = tx.prepare("INSERT INTO company_presets(preset_key,category_slug) VALUES(?,?)")?;
        for &(slug, name, keys) in defaults(kind) {
            tx.execute("INSERT INTO categories(slug,name) VALUES(?,?) ON CONFLICT(slug) DO NOTHING", [slug, name])?;
            for key in keys.split_whitespace() {
                preset.execute([key, slug])?;
            }
        }
    }
    tx.execute("INSERT INTO setup_completion VALUES(1,unixepoch())", [])?;
    Ok(())
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn interrupted_finish_rolls_back_and_preserves_catalogs() -> Result<()> {
    use crate::store::{Store, uuid};
    let root = std::env::temp_dir().join(format!("finish-{:x?}", uuid()?));
    let owner = ("owner", "synthetic password");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    let session = store.unlock(owner)?;
    session.advance(id, Action::Start)?;
    session.advance(id, Action::Skip)?;
    session.advance(id, Action::Pick("electronics"))?;
    let db = &session.authorize(id, Operation::Settings)?.books;
    db.execute_batch(
        "CREATE TABLE categories(slug TEXT PRIMARY KEY, name TEXT NOT NULL) STRICT;
         INSERT INTO categories VALUES('televisions','My TVs');
         CREATE TEMP TRIGGER interrupt BEFORE UPDATE OF step ON onboarding
         WHEN new.step=5 BEGIN SELECT RAISE(ABORT,'power failure'); END;"
    )?;
    assert!(session.advance(id, Action::Finish).is_err());
    assert!(!db.table_exists(None, "setup_completion")?);
    assert!(!db.table_exists(None, "company_presets")?);
    drop(session);
    let session = store.unlock(owner)?;
    session.advance(id, Action::Finish)?;
    let db = &session.authorize(id, Operation::Settings)?.books;
    let counts = || db.query_row(
        "SELECT (SELECT count(*) FROM categories), (SELECT count(*) FROM company_presets),
                (SELECT name FROM categories WHERE slug='televisions'), completed_at FROM setup_completion",
        [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
    );
    let stamp = counts()?.3;
    assert!(stamp > 0);
    assert_eq!(counts()?, (11, 45, "My TVs".into(), stamp));
    session.advance(id, Action::Finish)?;
    assert_eq!(counts()?, (11, 45, "My TVs".into(), stamp));

    // Simulate a partially populated catalog imported before Review.
    db.execute_batch(
        "DELETE FROM setup_completion;
         UPDATE onboarding SET step=4, kind='pharmacy';
         DELETE FROM company_presets WHERE preset_key!='television';
         DELETE FROM categories WHERE slug!='televisions';"
    )?;
    session.advance(id, Action::Finish)?;
    assert_eq!(counts()?, (2, 1, "My TVs".into(), counts()?.3));
    assert_eq!(db.query_row("SELECT preset_key FROM company_presets", [], |r| r.get::<_, String>(0))?, "television");
    drop(session);
    drop(store);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Step {
    Welcome = 1,
    Details,
    Products,
    Review,
}

pub struct Profile {
    pub step: Step,
    pub name: String,
    pub gstin: Option<String>,
    pub state: String,
    pub kind: String,
}

pub enum Setup {
    Wait,
    Admin(Profile),
}

#[derive(Clone, Copy)]
pub enum Action<'a> {
    Start,
    Details(&'a str, &'a str, &'a str),
    Pick(&'a str),
    Back,
    Skip,
    Finish,
}

// Indexed by GST code, including gaps for retired territories.
pub(super) const STATES: &[&str] = &[
        "", "Jammu and Kashmir", "Himachal Pradesh", "Punjab", "Chandigarh",
        "Uttarakhand", "Haryana", "Delhi", "Rajasthan", "Uttar Pradesh", "Bihar",
        "Sikkim", "Arunachal Pradesh", "Nagaland", "Manipur", "Mizoram", "Tripura",
        "Meghalaya", "Assam", "West Bengal", "Jharkhand", "Odisha", "Chhattisgarh",
        "Madhya Pradesh", "Gujarat", "", "Dadra and Nagar Haveli and Daman and Diu",
        "Maharashtra", "", "Karnataka", "Goa", "Lakshadweep", "Kerala", "Tamil Nadu",
        "Puducherry", "Andaman and Nicobar Islands", "Telangana", "Andhra Pradesh", "Ladakh",
    ];

pub(super) fn state_code(input: &str) -> Result<String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(String::new());
    }
    let code = STATES.iter().position(|s| s.eq_ignore_ascii_case(input))
        .or_else(|| input.parse().ok())
        .filter(|&i| STATES.get(i).is_some_and(|s| !s.is_empty()))
        .ok_or("invalid state")?;
    Ok(format!("{code:02}"))
}

impl Session {
    pub(in crate::store) fn begin_setup(&self, company: u64) -> Result<()> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        db.execute_batch(
            "CREATE TABLE onboarding(
                id INTEGER PRIMARY KEY CHECK(id=1),
                step INTEGER NOT NULL CHECK(step BETWEEN 1 AND 5),
                name TEXT NOT NULL, gstin TEXT, state TEXT NOT NULL,
                kind TEXT NOT NULL CHECK(kind IN ('mixed','electronics','grocery','pharmacy','stationery'))
             ) STRICT;
             INSERT INTO onboarding VALUES(1,1,'',NULL,'','mixed');"
        )?;
        Ok(())
    }

    pub fn setup_state(&self, company: u64) -> Result<Option<Setup>> {
        let active = self.authorize(company, Operation::Billing)?;
        let db = &active.books;
        // Books created before the wizard already have an established workflow.
        if !db.table_exists(None, "onboarding")? {
            return Ok(None);
        }
        let step = match db.query_row("SELECT step FROM onboarding WHERE id=1", [], |r| r.get::<_, i64>(0))? {
            1 => Step::Welcome,
            2 => Step::Details,
            3 => Step::Products,
            4 => Step::Review,
            5 => return Ok(None),
            _ => return Err(DENIED.into()),
        };
        if !active.admin {
            return Ok(Some(Setup::Wait));
        }
        let profile = db.query_row("SELECT name,gstin,state,kind FROM onboarding WHERE id=1", [], |r| {
            Ok(Profile { step, name: r.get(0)?, gstin: r.get(1)?, state: r.get(2)?, kind: r.get(3)? })
        })?;
        Ok(Some(Setup::Admin(profile)))
    }

    pub fn advance(&self, company: u64, action: Action<'_>) -> Result<Option<Setup>> {
        let db = &self.authorize(company, Operation::Settings)?.books;
        let tx = db.unchecked_transaction()?;
        let mut profile = match self.setup_state(company)? {
            Some(Setup::Admin(profile)) => profile,
            None if matches!(action, Action::Finish) && db.table_exists(None, "setup_completion")? => {
                return Ok(None);
            }
            _ => return Err(DENIED.into()),
        };
        let next = match (profile.step, action) {
            (Step::Welcome, Action::Start) => Step::Details as i64,
            (Step::Details, Action::Details(name, gstin, state)) if !name.trim().is_empty() => {
                profile.name = name.trim().to_owned();
                profile.gstin = (!gstin.trim().is_empty()).then(|| gstin.trim().to_ascii_uppercase());
                profile.state = state_code(state)?;
                Step::Products as i64
            }
            (Step::Details, Action::Skip) => Step::Products as i64,
            (Step::Products, Action::Pick(kind)) => {
                profile.kind = kind.to_owned();
                Step::Review as i64
            }
            (Step::Products, Action::Skip) => Step::Review as i64,
            (Step::Welcome, Action::Skip) => 5,
            (Step::Review, Action::Finish) => {
                initialize(&tx, &profile.kind)?;
                5
            }
            (step, Action::Back) if step != Step::Welcome => step as i64 - 1,
            _ => return Err(DENIED.into()),
        };
        tx.execute("UPDATE onboarding SET step=?,name=?,gstin=?,state=?,kind=? WHERE id=1",
            params![next, profile.name, profile.gstin, profile.state, profile.kind])?;
        let result = self.setup_state(company)?;
        tx.commit()?;
        Ok(result)
    }
}
