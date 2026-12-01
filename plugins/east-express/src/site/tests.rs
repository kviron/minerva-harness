#[cfg(test)]
mod validation_tests {
    use super::super::sql::validate_select;
    #[test]
    fn sql_filter_rejects_writes() {
        for sql in ["delete from t", "select 1; select 2", "select * into t from a", "select $$unsafe$$"] {
            assert!(validate_select(sql).is_err());
        }
        assert!(validate_select("select 'delete' as name -- update\n").is_ok());
    }
}

#[cfg(test)]
mod delivery_tests {
    use super::super::{hotfix::*, queries::*};
    use openidea_plugin::Error;
    use openidea_plugin::{HttpResponse, mock::MockHost};
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn hotfix_plan_requires_hash_and_is_claimed_before_unknown_delivery() {
        let mock = MockHost::install().with_capabilities(&["storage", "secrets", "net:dev.oe-it.ru"]);
        mock.set_setting("oeUserLogin", r#""user""#);
        mock.set_secret("oe-user-password", "hidden");
        let posts = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = posts.clone();
        mock.on_fetch(move |request| {
            if request.method=="POST"&&request.url.contains("hf.php") {count.set(count.get()+1);return Err(Error::Failed("timeout".into()));}
            let html=r#"<main><input name="hf_type" value="hf"><input name="scope" value="all"><select name="branch"><option value="">Default</option></select><input name="releases[r-3.7]" value="1"><select name="wave_from[r-3.7]"><option value="wave1">rev:100</option></select></main>"#;
            Ok(HttpResponse{status:200,headers:vec![],body:html.as_bytes().to_vec()})
        });
        let p=hotfix_plan(json!({"type":"hf","worknumber":"12345","scope":{"kind":"all"},"branch":"","comment":"test","releases":[{"release":"r-3.7","waveFrom":"wave1","revision":200,"body":"select 1"}]})).unwrap();
        let q = json!({"operationId":Uuid::new_v4(),"planId":p["planId"],"expectedPlanHash":p["planHash"],"confirmed":true});
        let first = hotfix_create(q.clone()).unwrap();
        assert_eq!(first["state"], "unknown");
        assert_eq!(hotfix_create(q.clone()).unwrap(), first);
        assert_eq!(posts.get(), 1);
        let mut other = q;
        other["operationId"] = json!(Uuid::new_v4());
        assert!(hotfix_create(other).is_err());
        assert_eq!(posts.get(), 1);
    }

    #[test]
    fn recognizes_hotfix_script_redirect_without_executing_javascript() {
        let mock = MockHost::install().with_capabilities(&["storage", "secrets", "net:dev.oe-it.ru"]);
        mock.set_setting("oeUserLogin", r#""user""#);
        mock.set_secret("oe-user-password", "hidden");
        mock.on_fetch(|request| {
            let html=if request.method=="POST"&&request.url.contains("hf.php") {
                r#"<script>window.location.href='/разработка:scripts:hf.php?hfid=42';</script>"#
            } else {
                r#"<main><input name="hf_type" value="hf"><input name="scope" value="all"><select name="branch"><option value="">Default</option></select><input name="releases[r-3.7]" value="1"><select name="wave_from[r-3.7]"><option value="wave1">rev:100</option></select></main>"#
            };
            Ok(HttpResponse{status:200,headers:vec![],body:html.as_bytes().to_vec()})
        });
        let plan=hotfix_plan(json!({"type":"hf","worknumber":"12345","scope":{"kind":"all"},"branch":"","comment":"test","releases":[{"release":"r-3.7","waveFrom":"wave1","revision":200,"body":"select 1"}]})).unwrap();
        let receipt=hotfix_create(json!({"operationId":Uuid::new_v4(),"planId":plan["planId"],"expectedPlanHash":plan["planHash"],"confirmed":true})).unwrap();
        assert_eq!(receipt["id"], 42);
        assert_eq!(receipt["state"], "submitted");
        assert_eq!(receipt["verification"], "unknown");
    }
    #[test]
    fn uncertain_query_is_not_posted_twice() {
        let mock = MockHost::install().with_capabilities(&["storage", "secrets", "net:dev.oe-it.ru"]);
        mock.set_setting("oeUserLogin", r#""user""#);
        mock.set_secret("oe-user-password", "hidden");
        let posts = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = posts.clone();
        mock.on_fetch(move |request| {
            if request.method == "POST" && request.url.contains("query.php") {
                count.set(count.get() + 1);
                return Err(Error::Failed("timeout".into()));
            }
            Ok(HttpResponse { status: 200, headers: vec![], body: br#"<main><input name="scope" value="selected"><input name="scope" value="all"><input name="releases[r-3.7]" value="on"></main>"#.to_vec() })
        });
        let q = json!({"operationId":Uuid::new_v4(),"sql":"select 1","scope":{"kind":"all"},"comment":"test"});
        let first = query_start(q.clone()).unwrap();
        assert_eq!(first["state"], "unknown");
        assert_eq!(query_start(q.clone()).unwrap(), first);
        assert_eq!(posts.get(), 1);
        let mut changed = q;
        changed["sql"] = json!("select 2");
        assert!(query_start(changed).is_err());
    }
}
