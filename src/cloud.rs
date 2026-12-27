#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn password_requires_an_active_assigned_store() {
        let mut profile = json!([{"id":"a","company_id":"b","role":"inventor",
            "companies":{"id":"b","name":"Test","status":"active"}}]);
        let login = |rows: &serde_json::Value| password(" A@Example.Org ", " secret ", |path, body, token| {
            Ok(match path {
                "/auth/v1/token?grant_type=password" => {
                    assert_eq!(body, Some(json!({"email":"a@example.org","password":"secret"})));
                    json!({"access_token":"temporary","user":{"id":"a"}})
                }
                "/rest/v1/rpc/get_app_access_status" => json!({"maintenance_mode":false}),
                _ => {
                    assert_eq!(token, Some("temporary"));
                    rows.clone()
                }
            })
        });
        assert_eq!(login(&profile).unwrap().company, "Test");
        profile[0]["companies"]["status"] = json!("suspended");
        assert!(login(&profile).is_err());
        assert!(login(&json!([])).is_err());
    }
}
