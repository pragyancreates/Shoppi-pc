use super::{DENIED, Operation, Result, Session, params};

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
fn state_code(input: &str) -> Result<String> {
    const STATES: &[&str] = &[
        "", "Jammu and Kashmir", "Himachal Pradesh", "Punjab", "Chandigarh",
        "Uttarakhand", "Haryana", "Delhi", "Rajasthan", "Uttar Pradesh", "Bihar",
        "Sikkim", "Arunachal Pradesh", "Nagaland", "Manipur", "Mizoram", "Tripura",
        "Meghalaya", "Assam", "West Bengal", "Jharkhand", "Odisha", "Chhattisgarh",
        "Madhya Pradesh", "Gujarat", "", "Dadra and Nagar Haveli and Daman and Diu",
        "Maharashtra", "", "Karnataka", "Goa", "Lakshadweep", "Kerala", "Tamil Nadu",
        "Puducherry", "Andaman and Nicobar Islands", "Telangana", "Andhra Pradesh", "Ladakh",
    ];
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
        let Some(Setup::Admin(mut profile)) = self.setup_state(company)? else {
            return Err(DENIED.into());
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
            (Step::Welcome, Action::Skip) | (Step::Review, Action::Finish) => 5,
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
